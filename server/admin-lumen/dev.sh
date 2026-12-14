#!/usr/bin/env bash
# Lokales Testen der Admin-Oberfläche (Lumen) mit echtem Server und Testdaten.
# Befehle: start (Standard), stop, reset, code, logs
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
SERVER_DIR="$(cd "$HERE/.." && pwd)"
DEV="$HERE/.dev"
DATA="$DEV/data"
PIDFILE="$DEV/server.pid"
LOG="$DEV/server.log"
SECRET="$DEV/totp-secret"
INVITE="$DEV/invite-code"
READY="$DEV/ready"
BIN="$SERVER_DIR/target/debug/tandem-server"

PORT=8790
BASE="http://localhost:$PORT"
ADMIN_USER="admin"
ADMIN_PASS="admin-passwort-123"

usage() {
  cat <<EOF
Aufruf: ./dev.sh [start|stop|reset|code|logs]
  start   Oberfläche und Server bauen, Server starten, beim ersten Mal Testdaten anlegen (Standard)
  stop    Server beenden
  reset   Testdaten (.dev/) löschen
  code    aktuellen 6-stelligen TOTP-Code ausgeben
  logs    Server-Log anzeigen (folgt)
EOF
}

totp_now() {
  if [ ! -f "$SECRET" ]; then
    echo "Kein TOTP-Secret unter $SECRET – zuerst ./dev.sh start ausführen." >&2
    return 1
  fi
  python3 - "$SECRET" <<'PY'
import base64, hashlib, hmac, struct, sys, time
secret = open(sys.argv[1]).read().strip().replace(" ", "").upper()
key = base64.b32decode(secret + "=" * (-len(secret) % 8))
counter = int(time.time()) // 30
h = hmac.new(key, struct.pack(">Q", counter), hashlib.sha1).digest()
o = h[-1] & 0x0F
print(f"{(struct.unpack('>I', h[o:o + 4])[0] & 0x7FFFFFFF) % 1000000:06d}")
PY
}

json_body() {
  # Paare Schlüssel Wert -> JSON-Objekt (alles Strings)
  python3 -c 'import json, sys; print(json.dumps(dict(zip(sys.argv[1::2], sys.argv[2::2]))))' "$@"
}

json_get() {
  # verschachtelten String lesen: json_get user id
  python3 -c '
import json, sys
try:
    d = json.load(sys.stdin)
except Exception:
    d = None
for k in sys.argv[1:]:
    if not isinstance(d, dict):
        d = None
        break
    d = d.get(k)
print(d if isinstance(d, str) else "")
' "$@"
}

api_post() {
  # api_post PFAD JSON [SITZUNGS-TOKEN]
  local path="$1" body="$2" tok="${3:-}"
  local args=(-sS -X POST "$BASE/admin/api$path" -H 'Content-Type: application/json' -H 'X-Tandem-Admin: 1' --data "$body")
  if [ -n "$tok" ]; then
    args+=(-H "Cookie: __Host-tandem-admin=$tok")
  fi
  curl "${args[@]}"
}

stop_server() {
  if [ -f "$PIDFILE" ]; then
    local pid
    pid="$(cat "$PIDFILE" 2>/dev/null || true)"
    if [ -n "$pid" ] && kill -0 "$pid" 2>/dev/null; then
      kill -TERM "$pid" 2>/dev/null || true
      for _ in $(seq 1 60); do
        kill -0 "$pid" 2>/dev/null || break
        sleep 0.1
      done
      if kill -0 "$pid" 2>/dev/null; then
        kill -KILL "$pid" 2>/dev/null || true
      fi
      rm -f "$PIDFILE"
      echo "Server gestoppt (PID $pid)."
      return 0
    fi
    rm -f "$PIDFILE"
  fi
  return 0
}

wait_health() {
  local pid="$1"
  for _ in $(seq 1 100); do
    if ! kill -0 "$pid" 2>/dev/null; then
      echo "Server ist beim Start abgebrochen. Letzte Logzeilen:" >&2
      tail -n 20 "$LOG" >&2 || true
      rm -f "$PIDFILE"
      return 1
    fi
    if curl -fsS "$BASE/health" >/dev/null 2>&1; then
      return 0
    fi
    sleep 0.1
  done
  echo "Server antwortet nicht auf $BASE/health. Letzte Logzeilen:" >&2
  tail -n 20 "$LOG" >&2 || true
  return 1
}

create_note() {
  # create_note VAULT PFAD TEXT – Fehler sind Hinweise, kein Abbruch
  local space="$1" path="$2" text="$3"
  local body resp
  body="$(json_body path "$path" text "$text")"
  resp="$(api_post "/spaces/$space/files" "$body" "$TOKEN")"
  if [ -z "$(printf '%s' "$resp" | json_get id)" ]; then
    echo "  Hinweis: Notiz $space/$path nicht angelegt: $resp" >&2
  fi
}

setup_admin() {
  local link code body resp secret hdr out status token
  echo "Richte Admin-Zugang ein …"
  link="$("$BIN" --data "$DATA" admin setup "$ADMIN_USER")"
  code="$(printf '%s\n' "$link" | sed -n 's/.*#setup=//p' | head -n1 | tr -d '\r[:space:]')"
  if [ -z "$code" ]; then
    echo "Kein Einrichtungscode erhalten: $link" >&2
    return 1
  fi

  body="$(json_body code "$code" password "$ADMIN_PASS")"
  resp="$(curl -sS -X POST "$BASE/admin/api/setup/start" -H 'Content-Type: application/json' -H 'X-Tandem-Admin: 1' --data "$body")"
  secret="$(printf '%s' "$resp" | json_get secret)"
  if [ -z "$secret" ]; then
    echo "setup/start fehlgeschlagen: $resp" >&2
    return 1
  fi
  printf '%s\n' "$secret" > "$SECRET"
  chmod 600 "$SECRET"

  body="$(json_body code "$code" totp "$(totp_now)")"
  hdr="$DEV/setup-finish.headers"
  out="$DEV/setup-finish.json"
  status="$(curl -sS -D "$hdr" -o "$out" -w '%{http_code}' -X POST "$BASE/admin/api/setup/finish" -H 'Content-Type: application/json' -H 'X-Tandem-Admin: 1' --data "$body")"
  resp="$(cat "$out")"
  if [ "$status" != "200" ] || [ -z "$(printf '%s' "$resp" | json_get user id)" ]; then
    echo "setup/finish fehlgeschlagen (HTTP $status): $resp" >&2
    rm -f "$hdr" "$out"
    return 1
  fi
  token="$(tr -d '\r' < "$hdr" | sed -n 's/^[Ss]et-[Cc]ookie: __Host-tandem-admin=\([^;]*\).*/\1/p' | head -n1)"
  rm -f "$hdr" "$out"
  if [ -z "$token" ]; then
    echo "setup/finish lieferte kein Sitzungs-Cookie." >&2
    return 1
  fi
  TOKEN="$token"
}

cmd_start() {
  if [ ! -x "$HERE/build.sh" ]; then
    echo "build.sh fehlt oder ist nicht ausführbar: $HERE/build.sh" >&2
    exit 1
  fi
  if [ "${DEV_SKIP_BUILD:-}" != "1" ]; then
    echo "Baue Oberfläche …"
    (cd "$HERE" && ./build.sh)
    echo "Baue Server …"
    (cd "$SERVER_DIR" && cargo build)
  fi

  mkdir -p "$DEV"

  local fresh=0
  if [ ! -f "$READY" ]; then
    fresh=1
    rm -rf "$DATA"
    rm -f "$SECRET" "$INVITE" "$PIDFILE"
  fi

  stop_server

  if [ "$fresh" = "1" ]; then
    echo "Lege Testdaten an …"
    "$BIN" --data "$DATA" space add notizen "Notizen" >/dev/null
    "$BIN" --data "$DATA" space add projekt "Projekt" >/dev/null
    "$BIN" --data "$DATA" user add alice "Alice" >/dev/null
    "$BIN" --data "$DATA" user add bob "Bob" >/dev/null
    "$BIN" --data "$DATA" user add "$ADMIN_USER" "Admin" >/dev/null
    "$BIN" --data "$DATA" space member notizen alice owner >/dev/null
    "$BIN" --data "$DATA" space member notizen bob write >/dev/null
    "$BIN" --data "$DATA" space member projekt alice owner >/dev/null
    "$BIN" --data "$DATA" space member projekt bob read >/dev/null
    "$BIN" --data "$DATA" invite bob --hours 72 --space notizen > "$INVITE"
  fi

  : > "$LOG"
  TANDEM_LISTEN="127.0.0.1:$PORT" "$BIN" --data "$DATA" serve >> "$LOG" 2>&1 &
  local pid=$!
  echo "$pid" > "$PIDFILE"
  if ! wait_health "$pid"; then
    exit 1
  fi

  if [ "$fresh" = "1" ]; then
    setup_admin
    echo "Lege Notizen und Sicherung an …"
    create_note notizen "Willkommen.md" $'# Willkommen\n\nDieser Vault gehört zu den Testdaten von `./dev.sh`.\n'
    create_note notizen "Notizen/Erste Schritte.md" $'# Erste Schritte\n\n- Admin-Oberfläche unter http://localhost:8790/admin2/ öffnen\n- Mit Kennung, Passwort und 2FA-Code anmelden\n'
    create_note notizen "Projekte/Plan.md" $'# Plan\n\n1. Testdaten prüfen\n2. Sicherung kontrollieren\n'
    create_note projekt "Ueberblick.md" $'# Überblick\n\nBeispielnotiz im zweiten Vault.\n'
    sleep 0.5
    local resp
    resp="$(api_post "/backups" "$(json_body label "Testdaten")" "$TOKEN")"
    if [ -z "$(printf '%s' "$resp" | json_get name)" ]; then
      echo "Sicherung anlegen fehlgeschlagen: $resp" >&2
      exit 1
    fi
    touch "$READY"
  fi

  echo
  echo "Tandem Admin läuft:"
  echo "  neu (Lumen): $BASE/admin2/"
  echo "  alt:         $BASE/admin/"
  echo "  Kennung:     $ADMIN_USER"
  echo "  Passwort:    $ADMIN_PASS"
  echo "  2FA-Code:    ./dev.sh code"
  if [ "$fresh" = "1" ]; then
    echo "  Hinweis:     Der bei der Einrichtung benutzte Code ist verbraucht – beim ersten Anmelden ggf. 30 s auf den nächsten warten."
  fi
  if [ -f "$INVITE" ]; then
    echo "  Einladung:   $(tr -d '\r\n' < "$INVITE") (bob, Vault notizen)"
  fi
  echo "  Daten:       $DATA"
  echo "  Log:         ./dev.sh logs"
}

case "${1:-start}" in
  start)
    cmd_start
    ;;
  stop)
    stop_server
    ;;
  reset)
    stop_server
    rm -rf "$DEV"
    echo "Testdaten gelöscht ($DEV)."
    ;;
  code)
    totp_now
    ;;
  logs)
    if [ -f "$LOG" ]; then
      tail -n 100 -f "$LOG"
    else
      echo "Keine Logdatei unter $LOG – zuerst ./dev.sh start ausführen." >&2
      exit 1
    fi
    ;;
  -h|--help|help)
    usage
    ;;
  *)
    usage >&2
    exit 2
    ;;
esac
