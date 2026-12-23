# Admin-Oberfläche

Web-Verwaltung unter `https://<host>/admin/`. Sie wird vom `tandem-server` selbst ausgeliefert. Die Oberfläche ist in Rust/WASM geschrieben (Framework Lumivy), die Quellen liegen in `server/admin-ui/`, gebaut wird sie mit `server/admin-ui/build.sh`, und die fertigen Dateien aus `server/admin-ui/dist/` werden in den Binary eingebettet.

## Grundsätze

- **Kein Datenverkehr im Leerlauf:** Die Seite fragt nichts im Hintergrund ab, also kein Polling, kein WebSocket, keine Timer mit Netzwerkzugriff. Daten werden nur bei einer Aktion geladen (Navigation, Klick auf „Aktualisieren“, Speichern). Statische Dateien laufen über ETag, ein erneuter Aufruf kostet dann nur ein 304.
- **Sicherer Zugriff:**
  - **Anmeldung:** Kennung, Passwort (Argon2id) und TOTP-Code (Authenticator-App). Einrichten bzw. Zurücksetzen nur per Einmal-Link von der Server-Konsole.
  - **Sitzung:** Cookie `__Host-tandem-admin` (`Secure`, `HttpOnly`, `SameSite=Strict`, `Path=/`). Sie läuft nach 30 min ohne Anfrage oder spätestens nach 12 h ab und liegt serverseitig nur als Hash vor.
  - **CSRF-Schutz:** Jede Anfrage außer GET/HEAD an `/admin/api/*` braucht den Header `X-Tandem-Admin: 1`. Zusätzlich muss `Origin` (falls gesendet) zum Host passen.
  - **Bremsen:** Fehlversuche pro IP und pro Konto, ab 5 Fehlern eine Sperre, die sich verdoppelt. TOTP-Codes sind nur einmal gültig.
  - **Header:** strenge CSP (`script-src 'self' 'wasm-unsafe-eval'` für WASM, keine Inline-Skripte, `style-src 'self'` mit `style-src-attr 'unsafe-inline'` für Farbpunkte, `frame-ancestors 'none'`), `nosniff`, `no-referrer`. API-Antworten mit `no-store`.
  - **Audit-Log:** jede Änderung und jede Anmeldung.
  - **Abschalten:** `TANDEM_ADMIN=off` blendet `/admin` komplett aus.

## Einrichten

```bash
docker exec tandem /tandem-server admin setup alice
# → https://tandem.example.com/admin/#setup=<code>   (30 min gültig, einmalig)
```

Der Link öffnet die Einrichtung: Passwort festlegen, QR-Code mit der Authenticator-App scannen, Code bestätigen. Derselbe Befehl setzt den Zugang zurück (neues Passwort, neues Handy). Dabei werden alle Sitzungen beendet.
`admin list` zeigt die Admins, `admin remove <user>` entzieht die Rechte.

## API

Alle Antworten sind JSON, Fehler haben die Form `{"error": "Meldung auf Deutsch"}`. Zeiten sind Unix-Sekunden, nur `ts` im Vault-Index ist in Millisekunden (Plugin-Format).
`401` heißt: nicht (mehr) angemeldet, also Anmeldemaske zeigen.
`403` mit `{"error": …, "code": "reauth_required"}` heißt: Die Aktion ist kritisch und die letzte Bestätigung ist älter als 10 min. Nach `POST /admin/api/reauth` die Anfrage wiederholen (siehe „Erneute Bestätigung“ unten).

### Anmeldung

| Methode | Pfad | Body → Antwort |
|---|---|---|
| GET | `/admin/api/me` | → `{user:{id,name,color}, session, expires, passkeyOnly, reauthUntil}` oder 401 |
| POST | `/admin/api/login` | Schritt 1: `{user, password}` → `{ticket, methods:["passkey"?,"totp"?], passkey: null \| PublicKeyCredentialRequestOptions (base64url), passkeyOnly}`; 401 / 429. **Noch keine Sitzung.** Das Ticket gilt 5 min für höchstens 5 Versuche. Bei „Nur Passkey“ ist `methods` nur `["passkey"]` (erst nach richtigem Passwort erkennbar) |
| POST | `/admin/api/login/totp` | Schritt 2: `{ticket, code}` → wie `me` (setzt Cookie); 401 (Code falsch/benutzt, Ticket abgelaufen) / 403 (Zugang erlaubt nur Passkey) / 429 |
| POST | `/admin/api/login/passkey` | Schritt 2: `{ticket, credential:{id, response:{clientDataJSON, authenticatorData, signature}}}` (base64url) → wie `me` (setzt Cookie); 401 / 429 |
| GET | `/admin/api/passkeys` | → `[{id, name, created, lastUsed}]` |
| POST | `/admin/api/passkeys/options` | → PublicKeyCredentialCreationOptions (base64url, Challenge 5 min an die Sitzung gebunden). **Bestätigung nötig** |
| POST | `/admin/api/passkeys` | `{name, credential:{response:{clientDataJSON, attestationObject}}}` → `{id, name}`. **Bestätigung nötig** |
| DELETE | `/admin/api/passkeys/<id>` | → 204; 409, wenn es der letzte Passkey ist und „Nur Passkey“ an ist. **Bestätigung nötig** |
| GET | `/admin/api/passkey-only` | → `{on}` („Anmeldung nur mit Passkey“; wirkt nur, solange ein Passkey existiert) |
| PUT | `/admin/api/passkey-only` | `{on}` → `{on}`; 409 beim Einschalten ohne Passkey. **Bestätigung nötig** |
| GET | `/admin/api/reauth` | → `{fresh, until, methods, passkeyOnly}` (Stand der Bestätigung) |
| POST | `/admin/api/reauth/options` | → `{methods:["passkey"?,"totp"?], passkey: null \| PublicKeyCredentialRequestOptions, passkeyOnly}` (Challenge 5 min, an die Sitzung gebunden, einmal verwendbar) |
| POST | `/admin/api/reauth` | `{password, code}` oder `{credential}` (wie `login/passkey`) → `{until}`; 400 (falsch, zählt als Fehlversuch) / 403 (Code bei „Nur Passkey“) / 429 (Sperre) |
| GET | `/admin/api/reauth/check` | → 204, wenn die Bestätigung noch mindestens 1 min gilt, sonst 403 `reauth_required` (für Downloads per Link) |
| POST | `/admin/api/logout` | → 204 |
| POST | `/admin/api/setup/start` | `{code, password}` → `{user, secret, uri, qr}` (`qr` = SVG-Text, nur als `<img src="data:image/svg+xml;charset=utf-8,…">` einbinden) |
| POST | `/admin/api/setup/check` | `{code}` → `{user, staged}` (Link vorab prüfen; 400 = ungültig/abgelaufen; `staged` = Schritt 1 schon erledigt, das Geheimnis bleibt beim erneuten `start` gleich) |
| POST | `/admin/api/setup/finish` | `{code, totp}` → wie `me` (setzt Cookie) |
| GET | `/admin/api/sessions` | → `[{id, created, lastSeen, ip, agent, current}]` |
| POST | `/admin/api/sessions/end-others` | → `{ended}`. **Bestätigung nötig** |

### Übersicht, Protokoll

| Methode | Pfad | Antwort |
|---|---|---|
| GET | `/admin/api/overview` | `{version, rssKib, dbBytes, store:{users,spaces,docs,update_rows,update_bytes,snapshots,blobs,blob_bytes}, online:[Online], admins:[{user,created,lastLogin}]}` |
| GET | `/admin/api/audit?before=<id>&user=&action=&q=&since=` | `[{id, ts, user, ip, action, detail}]` (neueste zuerst, 100 pro Seite). Filter: `user` (exakt), `action` (Präfix, z. B. `file.` oder `login.failed`), `q` (Text in `detail`, ohne Groß/klein), `since` (Unix-s). Aktionen: `login`, `login.failed` (`user` = eingegebene Kennung, nicht unbedingt eine echte Person), `logout`, `admin.setup`, `sessions.end`, `user.add/edit/delete`, `invite`, `device.revoke/unrevoke/assign/delete/cleanup`, `space.add/rename/delete`, `member.set/remove`, `file.create/edit/upload/move/delete/undelete/restore`, `backup.create/delete/settings/download/restore`, `export` |

`Online` = `{user, name, color, device, token, deviceId, docs:["space/docId", …], files:[{space, doc, path}] (geöffnete Dateien ohne den Index; path null, wenn gelöscht), rttMs, bytesIn, bytesOut, updates, since}`

`overview` liefert zusätzlich `startedAt`, `backup: {auto, count, last: Backup|null, lastAuto: Backup|null}` und `attention: {vaultsWithoutMembers:[{id,name}], staleDevices:[{id, user, name, device, lastSeen}] (nicht gesperrt, > 30 Tage nicht gesehen), revokedDevices, failedLogins24h}`.

### Statistik

`GET /admin/api/stats?range=1h|6h|24h|48h|7d|30d|90d` →
```
{ range, step (60 = Minuten, 3600 = Stunden), now, startedAt, rssKib,
  series: [Point], total: Point,                 // Zeitreihe (max. 360 Punkte) und Summe über den Zeitraum
  users: [{id, updates}], spaces: [{id, updates}], // Nutzung im Zeitraum, absteigend ("admin-web" = Admin-Oberfläche)
  devices: [Online],                              // verbundene Geräte mit rttMs, bytesIn, bytesOut, updates, since
  recent: [{space, doc, path, updated}] }         // zuletzt geänderte Dateien (updated in Unix-Sekunden)
Point = { ts, dur (abgedeckte Sekunden: 60 = Minute, 3600 = Stunde; nach dem Zusammenfassen mehr – Punkte können unterschiedlich lang sein:
          bis 48 h stammen Zeiten vor dem letzten Neustart aus Stundenwerten), updates, awareness, bytesIn, bytesOut, blobUp, blobUpBytes, blobDown, blobDownBytes,
          conns (Spitze), rssKib (Spitze), procP50Us, procP95Us, procMaxUs (Server-Verarbeitung je Update),
          rttMs (mittlere Ping-Laufzeit der Geräte, 0 = keine Messung), rttN (Zahl der Minuten mit Messung; Gewicht) }
Stundenpunkte (aus der Datenbank) enthalten zusätzlich `users: {id: updates}` und `spaces: {id: updates}`. Minutenpunkte haben das nicht. Zusammengefasste Punkte decken unterschiedlich lange Zeiträume ab, maßgeblich ist `dur`.
procP95Us/procMaxUs sind in zusammengefassten Punkten und in `total` Spitzenwerte (Maximum der Teilstücke).
```
Erfasst wird ohne zusätzlichen Netzverkehr: Die Zähler laufen im Server mit. Die Latenz misst er über die ohnehin alle 30 s gesendeten WebSocket-Pings. Minuten liegen 48 h im RAM, Stunden 90 Tage in SQLite. `devices[].lastSeen` = zuletzt verbunden (läuft bei verbundenen Geräten minütlich mit, beim Trennen gesetzt; null = nie verbunden). `Online` enthält zusätzlich `deviceId` (= `token`, 12 Zeichen wie `devices[].id`), `rttMs` (null = noch keine Messung), `bytesIn`, `bytesOut`, `updates` und `since` (Unix-Sekunden).

### Sicherungen (Backups) und Export

Eine Sicherung ist eine konsistente Kopie der Datenbank (`data/backups/*.db`). Anhänge liegen unveränderlich nach Hash im Blob-Speicher und werden nie gelöscht, also passt jede Sicherung zu ihnen.
- **Automatisch:** stündliche Prüfung, ob die heutige fehlt (also einmal täglich kurz nach 0 Uhr UTC), Name `tandem-JJJJ-MM-TT.db`. Aufbewahrung nach Großvater-Vater-Sohn: die neuesten `keepDaily`, dazu je Woche bzw. Monat die neueste für die letzten `keepWeekly` Wochen und `keepMonthly` Monate.
- **Von Hand:** `manuell-JJJJ-MM-TT-hhmmss[-label].db`, wird nie automatisch gelöscht. Vor jedem Wiederherstellen legt der Server selbst eine an (Label „vor wiederherstellung“).

`Backup` = `{name, kind: "auto"|"manual", created (Unix-s), size (Bytes), label|null}`

| Methode | Pfad | Body → Antwort |
|---|---|---|
| GET | `/admin/api/backups` | → `{backups:[Backup] (neueste zuerst), settings:{auto, keepDaily, keepWeekly, keepMonthly}, nextAuto (Unix-s, null wenn aus), dbBytes, blobs:{count, bytes}}` |
| POST | `/admin/api/backups` | `{label?}` → Backup (jetzt sichern) |
| PUT | `/admin/api/backups/settings` | `{auto, keepDaily, keepWeekly, keepMonthly}` → `{settings, pruned:[name]}` (dünnt sofort aus; 400, wenn automatisch an und alles 0) |
| DELETE | `/admin/api/backups/{name}` | → 204 |
| GET | `/admin/api/backups/{name}/download` | Datenbank-Datei (SQLite) als Download, **ohne Zugangsdaten**: - Sitzungen, offene Setup-Codes, offene Einladungscodes, Geräte- und Dienst-Tokens werden geleert, Passwort-Hashes und TOTP-Geheimnisse in `admins` auf leer gesetzt und die Datei danach per `VACUUM` neu geschrieben, damit gelöschte Werte auch nicht in freien Seiten stehen. Passkey-Public-Keys, Personen, Vaults samt Inhalt, Verlauf und Einstellungen bleiben vollständig. Die Sicherung auf dem Server bleibt unverändert vollständig. **Bestätigung nötig** |
| GET | `/admin/api/backups/{name}/spaces` | → `[{id, name, files}]` (Vaults in der Sicherung) |
| GET | `/admin/api/backups/{name}/spaces/{space}/files` | → `{files:[Entry + status + livePath?], added:[Entry]}`; `status` vergleicht mit heute: `same` \| `changed` (Inhalt anders) \| `moved` (gleicher Inhalt, heute unter `livePath`) \| `missing` (heute gelöscht/nicht da); `added` = heute vorhandene Dateien, die es in der Sicherung nicht gab |
| GET | `/admin/api/backups/{name}/spaces/{space}/docs/{doc}` | → md `{id, path, kind, text}`; ink `{…, head, strokes, lines}`; blob `{…, hash, size}` (Stand in der Sicherung, für Vergleich/Vorschau) |
| POST | `/admin/api/backups/{name}/restore` | `{space, docs?:[docId], all?:bool, prune?:bool}` → `{restored, skipped:[{path, reason}], trashed, safety}`; stellt einzelne Dateien bzw. alle Dateien des Vaults auf den Stand der Sicherung zurück (Inhalt, Pfad, gelöschte zurückholen); `prune` (nur mit `all`) legt heute neue Dateien in den Papierkorb; `safety` = Name der vorher angelegten Sicherheitskopie |
| GET | `/admin/api/backups/{name}/spaces/{space}/export` | Vault im Stand der Sicherung als `.tar` (Notizen, Ink-Flächen, Anhänge) |
| GET | `/admin/api/spaces/{space}/export` | Vault im heutigen Stand als `.tar` |

`GET /admin/api/backups/{name}/spaces/{space}/raw/{doc}`: Datei im Stand der Sicherung (Notiz als Text, Anhang aus dem Blob-Speicher, für Vorschauen). Bezeichnungen manueller Sicherungen werden unverfälscht gespeichert, der Dateiname enthält nur eine ASCII-Form. Ist die automatische Sicherung aus, bleiben vorhandene automatische Sicherungen liegen. Beim Löschen eines Vaults bleiben seine Anhänge erhalten, damit ältere Sicherungen vollständig bleiben. Antwort von `restore`: `{restored (tatsächlich geändert), unchanged, skipped, trashed, safety}`.

**Kommandozeile (z. B. nächtlich per Cron in ein Git-Repo):**
```bash
docker exec tandem /tandem-server export notizen > notizen.tar          # laufender Stand
docker exec tandem /tandem-server export notizen --from tandem-2026-11-01.db > alt.tar
mkdir -p vault-git && tar -xf notizen.tar -C vault-git && git -C vault-git add -A && git -C vault-git commit -qm "Stand $(date +%F)"
```

Die Wiederherstellung läuft wie jede Admin-Änderung über den Hub. Verbundene Geräte übernehmen sie sofort. Eine ganze Datenbank-Sicherung zurückspielen (Notfall) geht nur auf dem Server: Container stoppen, `.db` nach `/data/tandem.db` kopieren, starten.

**Download vs. vollständige Wiederherstellung:** Für den Download erzeugt der Server eine temporäre Kopie im Sicherungsverzeichnis (nur für den Besitzer lesbar, Name `.tandem-download-*.tmp`), leert darin die Zugangsdaten-Tabellen bzw. -Spalten (siehe Tabelle) und löscht die Kopie nach dem Streamen. Ein Wiederherstellen einzelner Dateien bzw. ganzer Vaults (`/backups/{name}/restore`) berührt keine Zugangsdaten und funktioniert daher auch mit einer heruntergeladenen Datei, wenn man sie auf dem Server ablegt. Eine heruntergeladene Datei ersetzt **nicht** die Admin-Anmeldung: `admins` hat dort leere Hashes/Geheimnisse, `admin_sessions`, `admin_setup`, `tokens` und offene `invites` fehlen. Wer eine solche Datei als `/data/tandem.db` einsetzt, muss den Admin-Zugang per `tandem-server admin setup <person>` neu einrichten. Für eine vollständige Wiederherstellung inklusive Admin-Anmeldung die unveränderte Sicherung auf dem Server verwenden. Ein Upload einer Sicherungsdatei über die Admin-API gibt es nicht.

### Personen und Geräte

Ein Gerät (Token) gehört zu genau einem Vault, weil Anmeldung und Plugin-Einstellungen in Obsidian je Vault getrennt liegen. Zwei Vaults auf einem Rechner sind also zwei Einträge. Verwaltet werden sie im Vault unter „Geräte“ oder bei der Person, dort nach Vault gruppiert. Das Token kommt nur an seinen Vault (WebSocket und HTTP), Vault-Mitgliedschaft der Person vorausgesetzt.

Ein Token ohne Vault (vor 0.6 ausgestellt oder per `token issue`) bindet sich beim ersten Zugriff über den WebSocket an den geöffneten Vault. Rein über die Lese-API genutzte Tokens bleiben ungebunden und gelten für alle Vaults der Person, bis sie von Hand zugeordnet werden. Wird ein Vault gelöscht, verschwinden seine Geräte und offenen Einladungscodes mit.

| Methode | Pfad | Body → Antwort |
|---|---|---|
| GET | `/admin/api/users` | → `[{id, name, color, admin, spaces:[{id,name,role}], devices:[{id, device, space, created, lastSeen, revoked, online, rttMs}]}]` (`space` = Vault des Geräts, null = noch keiner) |
| POST | `/admin/api/users` | `{id, name, color?}` → User (409, wenn es die Kennung schon gibt) |
| PATCH | `/admin/api/users/{id}` | `{name?, color?}` → 204 |
| DELETE | `/admin/api/users/{id}` | → 204 (nicht sich selbst) |
| POST | `/admin/api/users/{id}/invite` | `{hours?, space?}` → `{code, hours, space}` (mit `space` gilt das Gerät nur für diesen Vault; 400 ohne Zugriff der Person). **Bestätigung nötig** |
| POST | `/admin/api/devices/{deviceId}/revoke` | → 204 (Gerät wird sofort getrennt) |
| POST | `/admin/api/devices/{deviceId}/unrevoke` | → 204 (Sperre aufheben) |
| POST | `/admin/api/devices/{deviceId}/space` | `{space}` → 204 (Gerät einem Vault zuordnen, verbindet sich neu; 400 ohne Zugriff der Person) |
| DELETE | `/admin/api/devices/{deviceId}` | → 204 (Gerät endgültig entfernen, wird sofort getrennt) |
| POST | `/admin/api/devices/cleanup` | `{revoked?: bool, inactiveDays?: n}` → `{removed}` (gesperrte und/oder seit n Tagen ungenutzte Geräte entfernen; gerade verbundene, nicht gesperrte bleiben) |

### Schnittstellen (Dienste der Lese-API)

Ein Dienst ist eine Person mit der Markierung `service`: Er hat in jedem Vault nur „Lesen“, darf nicht über den WebSocket verbinden (Fehler 403) und bekommt keine Einladungen. Seinen Token stellt der Admin direkt aus; er gilt für alle Vaults des Dienstes. In `GET /admin/api/users` erscheinen Dienste nicht, in Vault-Mitgliederlisten mit `service: true`.

| Methode | Pfad | Body → Antwort |
|---|---|---|
| GET | `/admin/api/services` | → `[{id, name, color, spaces:[{id,name,role}], tokens:[{id, device, space, created, lastSeen, revoked}], feeds}]` (`feeds` = offene Änderungs-Feeds, `lastSeen` = letzter Zugriff) |
| POST | `/admin/api/services` | `{id, name, spaces: [vault…]}` → `{id, token}` (Token nur in dieser Antwort). **Bestätigung nötig** |
| POST | `/admin/api/services/{id}/token` | → `{token}` (neuer Token, alle alten gesperrt; offene Feeds enden spätestens nach einer Minute). **Bestätigung nötig** |
| POST | `/admin/api/users/{id}/service` | → 204 (Person als Dienst übernehmen: Tokens bleiben gültig, Rollen werden „Lesen“, offene Einladungen verfallen). **Bestätigung nötig** |

Sperren, Entsperren, Löschen eines Tokens sowie Vault-Zugriff, Umbenennen und Löschen des Dienstes laufen über die Routen für Geräte, Personen und Mitglieder.

### Spaces (Vaults)

| Methode | Pfad | Body → Antwort |
|---|---|---|
| GET | `/admin/api/spaces` | → `[{id, name, seq, members:[{id,name,color,role}], stats:{docs,docBytes,blobs,blobBytes,updated}, online}]` |
| POST | `/admin/api/spaces` | `{id, name}` → 204 (409, wenn es die ID schon gibt) |
| PATCH | `/admin/api/spaces/{id}` | `{name}` → 204 |
| DELETE | `/admin/api/spaces/{id}` | `{confirm: "<id>"}` → 204 (löscht alles, auch Verlauf und Anhänge) |
| PUT | `/admin/api/spaces/{id}/members/{user}` | `{role: owner\|write\|read}` → 204 |
| DELETE | `/admin/api/spaces/{id}/members/{user}` | → 204 |

Rollen- und Mitgliedsänderungen trennen die betroffenen Geräte. Sie verbinden sich neu und bekommen dabei ihre neuen Rechte.

### Vault-Inhalte

`Entry` = `{id, path, kind: "md"|"ink"|"blob", hash?, size?, del, by, ts}`

| Methode | Pfad | Body → Antwort |
|---|---|---|
| GET | `/admin/api/spaces/{id}/files` | → `{files:[Entry], online:[Online]}` (auch gelöschte, `del: true`) |
| GET | `/admin/api/spaces/{id}/docs/{doc}` | → md: `{id, path, kind, text, version}`; ink: `{id, path, kind, head, strokes, lines}` |
| PUT | `/admin/api/spaces/{id}/docs/{doc}` | `{text, version, base?}` → `{version, merged, text?}`. Hat sich die Notiz seit `version` geändert und ist `base` (der Text zu `version`) dabei, überträgt der Server die eigenen Änderungen per 3-Wege-Merge auf den aktuellen Stand (`merged: true`, `text` = Ergebnis, das die UI übernehmen muss). **409** `{error, text, version}` nur, wenn sich die Änderungen überschneiden bzw. ohne `base`. Unveränderter Text erzeugt keinen Protokolleintrag. |
| POST | `/admin/api/spaces/{id}/files` | `{path, text?}` → `{id}` (nur `.md`/`.txt`; 409, wenn der Pfad belegt ist) |
| POST | `/admin/api/spaces/{id}/upload?path=<pfad>` | Rohdaten (max. 100 MiB) → `{id, hash, size}` (ersetzt einen vorhandenen Anhang) |
| POST | `/admin/api/spaces/{id}/move` | `{from, to}` → `{moved}` (Datei oder ganzer Ordner) |
| POST | `/admin/api/spaces/{id}/delete` | `{path}` → `{deleted}` (Datei oder ganzer Ordner, landet im Papierkorb = `del`) |
| POST | `/admin/api/spaces/{id}/undelete` | `{doc, path?}` → 204 (409, wenn der Pfad wieder belegt ist; mit `path` unter anderem Namen wiederherstellen, Endung muss zur Art passen) |
| GET | `/admin/api/spaces/{id}/raw/{doc}[?download=1]` | Inhalt einer Datei (Bilder/PDF inline, sonst Download) |
| GET | `/admin/api/spaces/{id}/search?q=<text>` | → `[{id, path, line, text}]` (Volltext in md, max. 200 Treffer) |
| GET | `/admin/api/spaces/{id}/history/{doc}` | → `[{ts, size}]` (Snapshots, neueste zuerst) |
| GET | `/admin/api/spaces/{id}/history/{doc}/{ts}` | → md: `{text}`; ink: `{strokes, lines}` |
| POST | `/admin/api/spaces/{id}/history/{doc}/{ts}/restore` | → `{version}` (nur md; als Diff, offene Editoren sehen es live) |

Alle Schreibzugriffe laufen über den Hub wie Updates eines Clients. Verbundene Obsidian-Instanzen sehen Änderungen sofort, und offene Editoren übernehmen sie live per CRDT.

## Grenzen

- Ink-Flächen (`.ink`) sind in der Oberfläche nur lesbar. Wiederherstellen aus dem Verlauf geht nur für Notizen, Ink-Flächen stellt man in Obsidian wieder her.
- Snapshots für den Verlauf entstehen höchstens stündlich beim Verdichten. Eine frisch angelegte Notiz hat daher noch keinen Verlauf.
- Die IP für die Fehlversuchs-Bremse ist die Adresse der Verbindung bzw. hinter einem eingetragenen Proxy die von ihm gemeldete (`TANDEM_TRUSTED_PROXIES`, siehe [INSTALL.md](INSTALL.md#13-reverse-proxy-mit-https)). Ohne diese Einstellung zählen hinter einem Proxy alle Anfragen unter der Proxy-Adresse.
- Die Bremse pro Kennung lebt im Arbeitsspeicher und beginnt nach einem Neustart von vorn.
- Die TOTP-Geheimnisse liegen in der Datenbank (`admins`) und damit in den Sicherungen auf dem Server. Heruntergeladene Sicherungen enthalten sie nicht (siehe oben); die Sicherungen auf dem Server müssen deshalb genauso geschützt werden wie die Datenbank selbst.

## Entwickeln

Die Oberfläche wird mit `server/admin-ui/build.sh` gebaut. Voraussetzungen: `rustup target add wasm32-unknown-unknown` und `wasm-bindgen-cli 0.2.130` (`cargo install wasm-bindgen-cli --version 0.2.130`); `wasm-opt` ist optional und wird zur Optimierung der WASM-Datei genutzt, wenn vorhanden. Ergebnis ist `server/admin-ui/dist/` (`index.html`, `boot.js`, `app.css`, `admin.js`, `admin_bg.wasm`), das der Server-Build einbettet.

```bash
server/admin-ui/build.sh
cd server && cargo build
TANDEM_ADMIN_UI_DIR=$PWD/admin-ui/dist ./target/debug/tandem-server --data /tmp/t serve   # UI-Dateien live von der Platte
```

Lokales Testen mit echtem Server und Testdaten: `server/admin-ui/dev.sh` (baut Oberfläche und Server, startet auf `localhost:8790` unter `/admin/`; Befehle `start`, `stop`, `reset`, `code`, `logs`).

Bekannte Lumivy-Lücke: `Scope::dispose()` gibt Signale nicht frei. Gemessen werden ca. 30–40 KB WASM-Speicher pro Seitenwechsel; ein Neuladen der Seite setzt den Speicher zurück.

Tests: `cargo test` (TOTP-Vektoren aus RFC 6238, Passwörter, Diff, Index) und `TANDEM_SERVER=rust node e2e/run.mjs m12` (Admin-Änderungen in echten Obsidian-Instanzen).

## Anmeldung: wie sie abgesichert ist

- **Zwei Schritte:** Kennung + Passwort (Argon2id) ergeben nur ein Ticket. Eine Sitzung gibt es erst mit dem zweiten Faktor: dem 6-stelligen Code (TOTP) oder einem **Passkey** (WebAuthn, ES256/EdDSA/RS256, Nutzerprüfung per PIN/Biometrie Pflicht). Passkeys richtet man angemeldet unter „Konto“ ein. Der Code bleibt als Rückfallweg, außer „Anmeldung nur mit Passkey“ ist eingeschaltet.
- **Passkeys** sind an die Domain gebunden (`TANDEM_PUBLIC_URL` bzw. Host). Eine Phishing-Seite bekommt keine gültige Antwort. Der Signaturzähler erkennt kopierte Schlüssel. Ein neuer Einrichtungslink (`admin setup`) löscht alle Passkeys des Zugangs.
- **Codes** gelten nur einmal, auch bei zwei gleichzeitigen Anmeldungen (bedingtes Speichern des Zeitschritts).
- **Fehlversuche beim Passwort:** keine Kontosperre, damit Fremde einen Admin nicht aussperren können. Nach 5 falschen Passwörtern für eine Kennung in 15 min wird sie gebremst: Jeder weitere Versuch wartet 2 s und läuft einzeln (höchstens ein Versuch alle 2 s, über alle IPs zusammen). Das richtige Passwort kommt trotzdem durch und hebt die Bremse auf. Unbekannte Kennungen werden genauso gebremst und bekommen dieselbe Antwort (401, gleicher Text, gleiche Argon2-Arbeit), die Kennung lässt sich also nicht erraten. Pro IP höchstens 10 Fehlversuche in 15 min (danach 429). Die Tabellen dafür sind auf 10 000 Einträge begrenzt.
- **Fehlversuche beim zweiten Faktor** (Code/Passkey, erst nach richtigem Passwort möglich): ab 5 Fehlern Sperre des Kontos ab 15 min, die sich je weitere 5 verdoppelt (max. 24 h). Aufheben mit `admin setup`.
- **Anmeldung nur mit Passkey** (Schalter unter „Konto“ → Passkeys): Der Code aus der Authenticator-App gilt dann weder beim Anmelden noch zum Bestätigen; eine Phishing-Seite, die Passwort und Code abfängt und weiterreicht, kommt so nicht mehr hinein. Einschalten geht nur mit mindestens einem Passkey. Den letzten Passkey kann man nicht entfernen, solange der Schalter an ist (der Server lehnt mit 409 ab, statt den Schalter still auszuschalten – der Schutz wird nie unbemerkt schwächer, und aussperren kann man sich so nicht). Steht der Schalter an, ohne dass ein Passkey existiert (z. B. eingespielte Datenbank), wirkt er nicht. Ob der Schalter an ist, verrät der Server erst nach richtigem Passwort. **Notfall** (alle Passkeys verloren): `docker exec tandem /tandem-server admin setup <kennung>` – der neue Einrichtungslink setzt Passwort und Code neu, löscht die Passkeys und schaltet „Nur Passkey“ aus.
- **Erneute Bestätigung** für kritische Aktionen: Passkey hinzufügen oder entfernen, „Nur Passkey“ umschalten, Schnittstelle anlegen, Token neu erzeugen, Person als Schnittstelle übernehmen, Einladungscode erzeugen, andere Sitzungen beenden, Sicherung herunterladen. Dafür muss die letzte Bestätigung höchstens 10 min zurückliegen (die Anmeldung zählt als Bestätigung), sonst antwortet der Server mit 403 `reauth_required`. Bestätigt wird mit Passwort + Code oder Passkey (bei „Nur Passkey“ nur Passkey) über `POST /admin/api/reauth`. Es gelten dieselben Bremsen wie beim zweiten Faktor (IP-Bremse, Kontosperre, Fehlversuche im Audit-Log); falsches Passwort und falscher Code bekommen dieselbe Antwort, und ein Code wird erst verbraucht, wenn auch das Passwort stimmt. Erfolg steht als `reauth` im Audit-Log. Die Oberfläche zeigt den Dialog „Aktion bestätigen“ und wiederholt danach die Anfrage; vor einem Sicherungs-Download fragt sie `reauth/check` ab. So kann eine gestohlene Sitzung (offener Rechner) nicht unbemerkt einen eigenen Passkey hinterlegen, Tokens erzeugen oder die Datenbank ziehen.
- **Client-IP:** Adresse der Verbindung oder, nur von eingetragenen Proxys, aus `X-Forwarded-For` (von rechts) bzw. dem eingestellten Header (`TANDEM_TRUSTED_PROXIES`, `TANDEM_CLIENT_IP_HEADER`, siehe [INSTALL.md](INSTALL.md#13-reverse-proxy-mit-https)). Fremde Clients können ihre IP so nicht mehr frei wählen.
- **Audit-Log:** höchstens 5000 Admin-Aktionen und getrennt davon 1000 Fehlversuche (`login.failed`). Fehlversuche mit unbekannter Kennung stehen nur im Server-Log, nicht im Audit-Log, damit Unangemeldete die Spuren echter Admin-Aktionen nicht verdrängen können.
- **Sitzung:** Cookie `__Host-…; Secure; HttpOnly; SameSite=Strict`, 30 min Leerlauf, höchstens 12 h. Schreibende Anfragen brauchen den Header `X-Tandem-Admin: 1` und eine passende `Origin` (CSRF).
- Geprüft durch `node e2e/run.mjs m15` (u. a. alle Routen ohne Sitzung, Replay, Phishing-Origin, Passkey ohne Passwort-Schritt, „Nur Passkey“, Bestätigung per Passkey) und `cargo test` (`admin::login_tests`).
