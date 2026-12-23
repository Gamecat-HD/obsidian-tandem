#!/usr/bin/env bash
# tandem-server auf dem Server aktualisieren – ohne Portainer-Stack-Update (das hängt dort zurzeit):
# statischen Binary bauen → Image auf dem Server bauen → Container per Docker-API mit gleicher Konfiguration
# neu erstellen. Klappt etwas nicht (Fehler, Strg+C, neuer Container nicht „healthy“), kommt der alte zurück.
#
# Reihenfolge: neuen Container als „tandem-neu“ anlegen (der alte läuft weiter) → alten stoppen und in „tandem-alt“
# umbenennen → neuen in „tandem“ umbenennen und starten → erst wenn er healthy ist, den alten löschen.
# Test mit nachgebildeter Docker-API: node --test deploy/redeploy.test.mjs
set -euo pipefail
cd "$(dirname "$0")/.."
# Einstellungen aus deploy/local.env (Vorlage: deploy/local.env.example)
[ -f deploy/local.env ] && . deploy/local.env
: "${PORTAINER_URL:?PORTAINER_URL fehlt (deploy/local.env)}" "${PORTAINER_ENDPOINT:?PORTAINER_ENDPOINT fehlt}"
TOKEN_FILE=${PORTAINER_TOKEN_FILE:-~/.config/portainer/token}
T=$(cat "${TOKEN_FILE/#\~/$HOME}")
B=$PORTAINER_URL/api/endpoints/$PORTAINER_ENDPOINT/docker
: "${TANDEM_PUBLIC_URL:?TANDEM_PUBLIC_URL fehlt}"
# Nie zwei Deploys gleichzeitig (mehrere Sitzungen deployen): der zweite wartet auf den ersten.
exec 9>"${XDG_RUNTIME_DIR:-/tmp}/tandem-redeploy.lock"
flock 9
W=$(mktemp -d)
OLD_ID=
NEW_ID=
PHASE=vorher # vorher → angelegt („tandem-neu“ existiert evtl.) → tausch (alter evtl. gestoppt) → fertig

# api METHODE PFAD [curl-Optionen …]: Antwort in $W/out, HTTP-Code in $CODE (000 = keine Verbindung).
# Schlägt bei Verbindungsfehlern und ab HTTP 400 fehl; 304 (läuft schon / steht schon) ist in Ordnung.
CODE=000
api() {
  local method=$1 path=$2 rc=0
  shift 2
  : > "$W/out"
  CODE=$(curl -sS -f --connect-timeout 10 --max-time 60 -X "$method" -H "X-API-Key: $T" -H "Content-Type: application/json" \
    -o "$W/out" -w '%{http_code}' "$@" "$B/$path" 2> "$W/err") || rc=$?
  return "$rc"
}

# Wie api, aber mit Wiederholungen bei Verbindungsfehlern und Serverfehlern (für den Rückweg).
api_retry() {
  local try
  for try in $(seq 1 20); do
    api "$@" && return 0
    case $CODE in 000 | 409 | 429 | 5??) ;; *) return 1 ;; esac
    [ "$try" = 1 ] && echo "  Docker-API antwortet nicht wie erwartet (HTTP $CODE), neuer Versuch …" >&2
    sleep 3
  done
  return 1
}

fail() {
  echo "FEHLER: $*" >&2
  exit 1
}

# Feld aus der letzten Antwort: „state“ (healthy, unhealthy, starting, sonst Containerstatus) oder ein Schlüssel wie Id.
field() {
  python3 - "$W/out" "$1" <<'PY' 2> /dev/null || echo '?'
import json, sys
d = json.load(open(sys.argv[1]))
s = d.get("State") or {}
print((s.get("Health") or {}).get("Status") or s.get("Status") or "?" if sys.argv[2] == "state" else d.get(sys.argv[2]) or "?")
PY
}

# Bis zu 60 s warten, bis der Container healthy ist; letzter Stand in $ST. Aussetzer der API zählen als Versuch.
ST=?
wait_healthy() {
  local i
  for i in $(seq 1 30); do
    if api GET "containers/$1/json"; then ST=$(field state); else ST="nicht abfragbar, HTTP $CODE"; fi
    [ "$ST" = healthy ] && return 0
    sleep 2
  done
  return 1
}

# Alten Container zurückholen. Arbeitet mit IDs und schaut nach, was wirklich passiert ist: Bei einem
# Verbindungsabbruch ist unklar, ob der letzte Befehl noch ausgeführt wurde.
rollback() {
  echo "Alter Container kommt zurück (bitte nicht abbrechen) …" >&2
  # Erst den neuen weg: Er belegt Port und Datenbank.
  if ! api_retry DELETE "containers/$NEW_ID?force=1" && [ "$CODE" != 404 ]; then return 1; fi
  api_retry GET "containers/$OLD_ID/json" || return 1
  if [ "$(field Name)" != /tandem ]; then
    api_retry POST "containers/$OLD_ID/rename?name=tandem" || return 1
  fi
  api_retry POST "containers/$OLD_ID/start" -d '{}' || return 1
  wait_healthy "$OLD_ID" || return 2
}

on_exit() {
  local code=$? rc=0
  # Ein zweites Strg+C oder ein geschlossenes Terminal darf den Rückweg nicht abbrechen.
  trap '' INT TERM HUP PIPE
  trap - EXIT
  set +e
  case $PHASE in
    angelegt)
      # Der alte Container wurde nicht angerührt, nur der neue muss weg.
      if api_retry DELETE "containers/${NEW_ID:-tandem-neu}?force=1" || [ "$CODE" = 404 ]; then
        echo "Abgebrochen. Der bisherige Container „tandem“ wurde nicht angehalten." >&2
      else
        echo "Abgebrochen. Der bisherige Container „tandem“ wurde nicht angehalten, aber „tandem-neu“ ließ sich nicht löschen (HTTP $CODE)." >&2
      fi
      ;;
    tausch)
      rollback
      rc=$?
      case $rc in
        0) echo "Deploy fehlgeschlagen. Es läuft wieder der bisherige Container „tandem“ (healthy)." >&2 ;;
        2) echo "ACHTUNG: Deploy fehlgeschlagen. Der bisherige Container „tandem“ ist gestartet, aber nicht healthy ($ST). Bitte prüfen." >&2 ;;
        *)
          echo "ACHTUNG: Deploy fehlgeschlagen und Rückweg nicht abgeschlossen (HTTP $CODE). Vermutlich läuft KEIN tandem-server." >&2
          echo "Von Hand in Portainer: neuen Container ${NEW_ID:0:12} löschen, alten Container ${OLD_ID:0:12} („tandem-alt“) in „tandem“ umbenennen und starten." >&2
          ;;
      esac
      [ "$code" = 0 ] && code=1
      ;;
  esac
  rm -rf "$W"
  exit "$code"
}
trap on_exit EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
trap 'exit 129' HUP
trap 'exit 141' PIPE

# Vorbedingungen: „tandem“ ist da, keine Reste eines früheren Deploys. Aktueller Stand landet in $W/old.json.
check_before() {
  if api GET containers/tandem-alt/json; then
    fail "Es gibt schon einen Container „tandem-alt“ (Rest eines früheren Deploys). Nichts verändert." \
      "Läuft „tandem“ einwandfrei: „tandem-alt“ in Portainer löschen. Fehlt „tandem“: „tandem-alt“ umbenennen und starten."
  fi
  [ "$CODE" = 404 ] || fail "Docker-API nicht erreichbar (HTTP $CODE): $(cat "$W/err")"
  if api GET containers/tandem-neu/json; then
    fail "Es gibt schon einen Container „tandem-neu“ (Rest eines abgebrochenen Deploys). Nichts verändert. Bitte in Portainer prüfen und löschen."
  fi
  [ "$CODE" = 404 ] || fail "Docker-API nicht erreichbar (HTTP $CODE): $(cat "$W/err")"
  if ! api GET containers/tandem/json; then
    [ "$CODE" = 404 ] && fail "Container „tandem“ nicht gefunden, nichts zu aktualisieren. Erstinstallation: docs/INSTALL.md"
    fail "Container „tandem“ nicht abfragbar (HTTP $CODE): $(cat "$W/err")"
  fi
  cp "$W/out" "$W/old.json"
  OLD_ID=$(field Id)
  [ "$OLD_ID" != '?' ] || fail "Unerwartete Antwort der Docker-API für „tandem“. Nichts verändert."
}
check_before

server/build-static.sh >/dev/null
VER=$(grep -m1 '^version' server/Cargo.toml | cut -d'"' -f2)
mkdir -p "$W/ctx/data"
cp deploy/Dockerfile.prebuilt "$W/ctx/Dockerfile"
cp server/target/x86_64-unknown-linux-musl/release/tandem-server "$W/ctx/"
tar -C "$W/ctx" -cf "$W/ctx.tar" Dockerfile tandem-server data
echo "Image bauen (tandem-server:$VER) …"
curl -sS --connect-timeout 10 -X POST -H "X-API-Key: $T" -H "Content-Type: application/x-tar" --data-binary @"$W/ctx.tar" \
  -o "$W/build.log" "$B/build?t=tandem-server:latest&t=tandem-server:$VER&rm=1" || fail "Image-Bau: Verbindung abgebrochen. Nichts verändert."
grep -q "Successfully tagged" "$W/build.log" || { tail -n 5 "$W/build.log" >&2; fail "Build fehlgeschlagen. Nichts verändert."; }

check_before # Der Bau dauert: Einstellungen und Vorbedingungen frisch lesen
TANDEM_PUBLIC_URL=$TANDEM_PUBLIC_URL TANDEM_TRUSTED_PROXIES=${TANDEM_TRUSTED_PROXIES:-} python3 - "$W" <<'PY'
import json, os, sys
W = sys.argv[1]
d = json.load(open(f"{W}/old.json"))
hc = d["HostConfig"]
env = [e for e in d["Config"]["Env"] if not e.startswith("TANDEM_PUBLIC_URL=")] + ["TANDEM_PUBLIC_URL=" + os.environ["TANDEM_PUBLIC_URL"]]
# Vertraute Proxys für die Client-IP: aus local.env, sonst der bisherige Wert des Containers
proxies = os.environ.get("TANDEM_TRUSTED_PROXIES", "")
if proxies:
    env = [e for e in env if not e.startswith("TANDEM_TRUSTED_PROXIES=")] + ["TANDEM_TRUSTED_PROXIES=" + proxies]
if not any(e.startswith("TANDEM_TRUSTED_PROXIES=") for e in env):
    print("WARNUNG: TANDEM_TRUSTED_PROXIES nicht gesetzt – hinter dem Proxy teilen sich alle Anfragen eine IP (docs/INSTALL.md 1.3)", file=sys.stderr)
keep = {k: hc[k] for k in ["Binds", "PortBindings", "RestartPolicy", "Memory", "PidsLimit", "ReadonlyRootfs", "SecurityOpt", "CapDrop", "Mounts", "LogConfig", "NetworkMode"] if hc.get(k) is not None}
cfg = {"Image": "tandem-server:latest", "Tty": True, "OpenStdin": True, "Env": env, "User": d["Config"]["User"],
       "Labels": d["Config"]["Labels"], "ExposedPorts": d["Config"]["ExposedPorts"], "Healthcheck": d["Config"].get("Healthcheck"), "HostConfig": keep,
       "NetworkingConfig": {"EndpointsConfig": {n: {"Aliases": v.get("Aliases") or ["tandem"]} for n, v in d["NetworkSettings"]["Networks"].items()}}}
json.dump(cfg, open(f"{W}/create.json", "w"))
PY

echo "Container austauschen …"
# Anlegen belegt weder Port noch Volume (das passiert erst beim Start), der alte läuft solange weiter.
PHASE=angelegt
api POST "containers/create?name=tandem-neu" --data @"$W/create.json" || fail "Neuer Container ließ sich nicht anlegen (HTTP $CODE): $(cat "$W/err")"
NEW_ID=$(field Id)
if [ "$NEW_ID" = '?' ]; then
  NEW_ID=
  fail "Neuer Container ließ sich nicht anlegen: unerwartete Antwort der Docker-API"
fi
PHASE=tausch
api POST "containers/$OLD_ID/stop?t=10" -d '{}' || fail "Alter Container ließ sich nicht anhalten (HTTP $CODE): $(cat "$W/err")"
api POST "containers/$OLD_ID/rename?name=tandem-alt" -d '{}' || fail "Alter Container ließ sich nicht umbenennen (HTTP $CODE): $(cat "$W/err")"
api POST "containers/$NEW_ID/rename?name=tandem" -d '{}' || fail "Neuer Container ließ sich nicht umbenennen (HTTP $CODE): $(cat "$W/err")"
api POST "containers/$NEW_ID/start" -d '{}' || fail "Neuer Container ließ sich nicht starten (HTTP $CODE): $(cat "$W/err")"
wait_healthy "$NEW_ID" || fail "Neuer Container nicht healthy ($ST)"
PHASE=fertig
echo "tandem-server $VER läuft (healthy)."
if ! api_retry DELETE "containers/$OLD_ID" && [ "$CODE" != 404 ]; then
  echo "WARNUNG: „tandem-alt“ ließ sich nicht löschen (HTTP $CODE). Bitte in Portainer löschen, sonst bricht der nächste Deploy ab." >&2
fi
