# Deploy

Allgemeine Installation (Docker, Reverse-Proxy, erstes Konto): **[docs/INSTALL.md](../docs/INSTALL.md)**.
Diese Seite beschreibt nur die Skripte für Deploys über die **Portainer-API**.

## Einstellungen

```bash
cp deploy/local.env.example deploy/local.env     # steht in .gitignore
```

| Variable | Bedeutung |
|---|---|
| `PORTAINER_URL` | z. B. `https://portainer.example.com` |
| `PORTAINER_ENDPOINT` | ID der Docker-Umgebung in Portainer |
| `PORTAINER_TOKEN_FILE` | Datei mit dem API-Key (Standard `~/.config/portainer/token`) |
| `TANDEM_PUBLIC_URL` | öffentliche Adresse, z. B. `https://tandem.example.com` |
| `TANDEM_ADMIN_USER` | Standard-Kennung für `admin-setup.sh` |
| `TANDEM_TRUSTED_PROXIES` | vertraute Proxys für die Client-IP, z. B. `private,cloudflare` (Cloudflare → NPM). `redeploy.sh` setzt den Wert im Container; fehlt er, bleibt der bisherige Wert des Containers |

Server-Adressen, IDs und Tokens gehören nur in `local.env`, nie ins Repo.

## Aktualisieren: `deploy/redeploy.sh`

1. baut den statischen Binary (`server/build-static.sh`, auf dem Server wird nichts kompiliert),
2. baut daraus per Docker-API das Image `tandem-server:<version>` und `:latest` (`Dockerfile.prebuilt`),
3. legt den neuen Container mit identischer Konfiguration als `tandem-neu` an (`inspect` → `create`), der alte läuft dabei weiter,
4. stoppt den alten und benennt ihn in `tandem-alt` um, benennt den neuen in `tandem` um und startet ihn,
5. löscht `tandem-alt` erst, wenn der neue „healthy“ ist (bis 60 s).

Geht ab Schritt 4 etwas schief (Fehler der API, Strg+C, Verbindungsabbruch, neuer Container nicht „healthy“), kommt automatisch der alte zurück; bei Verbindungsfehlern mit Wiederholungen. Am Ende steht, welcher Container läuft. Bleibt die API weg, nennt das Skript die Handgriffe für Portainer.

Liegt schon ein `tandem-alt` oder `tandem-neu` herum oder fehlt `tandem`, bricht das Skript ab, bevor es etwas baut oder anhält. Eine `flock`-Sperre verhindert gleichzeitige Deploys.

Test mit nachgebildeter Docker-API (spricht keinen echten Server an): `node --test deploy/redeploy.test.mjs`

## Admin-Zugang: `deploy/admin-setup.sh [kennung]`

Führt `tandem-server admin setup <kennung>` über die Portainer-Exec-API im Container aus und gibt den Einmal-Link aus (30 min gültig). Das ist nötig, weil das Image keine Shell hat und die Portainer-Konsole deshalb nicht geht.

## Hinweise

- `deploy/Dockerfile` baut im Container (mehrstufig, 1–2 GB RAM beim Bauen), `deploy/Dockerfile.prebuilt` nimmt einen fertigen Binary.
- Die Portainer-API hinter Cloudflare lehnt Pythons `urllib` ab (Error 1010), deshalb nutzen die Skripte `curl`.
- `docker-compose.yml`: lauscht nur auf `127.0.0.1:8095`, `mem_limit 128m`, read-only, ohne Capabilities, unprivilegierter Nutzer. Daten im Volume `tandem-data` (`/data/tandem.db`, `/data/blobs/`, `/data/backups/`).
