# Leistung

Alle Werte stammen aus reproduzierbaren Messungen im Repo. Gemessen am 2026-11-02 mit Tandem 0.4.0.

**Messrechner:** AMD Ryzen 7 5800X (8 Kerne / 16 Threads), 32 GB RAM, CachyOS, Obsidian 1.15.0 (Electron, headless), Rust 1.95, Node 22.
**Produktion:** VPS mit 4 vCPU / 8 GB, Docker, hinter Nginx Proxy Manager und Cloudflare.

## Auf einen Blick

| | Wert |
|---|---|
| Tastendruck von A bis im Editor von B (lokal) | **3,6 ms** Median, 4,5 ms p95 |
| Tastendruck bei 80 ms Netz-Rundlaufzeit | **83,9 ms** Median, also ~4 ms über der reinen Netzlaufzeit |
| Neue Notiz erscheint im Vault des anderen (lokal) | 3,4 ms Median |
| Anhang 5 MiB (lokal / 80 ms RTT) | 87 ms / 426 ms |
| Erstabgleich eines neuen Geräts, 1026 Dateien (lokal) | 1,8 s |
| Server-RAM in Produktion (echter Vault, ~4600 Dateien, 560 MB) | **5,9 MiB** |
| Server-RAM im Lasttest, 100 Clients × 200 Notizen | 47,7 MiB Spitze |
| Docker-Image | 11,5 MiB (`FROM scratch`, statischer musl-Binary) |
| Plugin `main.js` | 156 KB (49 KB gzip) |

Zum Vergleich: Die CouchDB von Self-hosted LiveSync, die Tandem ersetzt, belegte auf demselben Server **etwa 5,6 GB RAM**.

## Ende-zu-Ende-Latenz

Zwei echte Obsidian-Instanzen (A und B) mit dem Rust-Server. Gemessen wird nicht nur die Netzwerknachricht, sondern der ganze Weg: Eingabe bei A per Chrome DevTools Protocol → Yjs-Update → WebSocket → Server → WebSocket → Yjs → CodeMirror-Rendering bei B. Der Zeitstempel bei B kommt von einem `MutationObserver` auf dem Editor-DOM.

`latency-proxy.mjs` verzögert jedes Paket in beide Richtungen um den angegebenen Wert. „40 ms je Richtung“ entspricht etwa 80 ms Rundlaufzeit, also einer typischen Verbindung über Cloudflare mit Mobilfunk-Anteil.

| Messung | lokal (0 ms) | 40 ms je Richtung |
|---|---|---|
| Tastendruck A → im Editor von B (n=100) | Median **3,6 ms** · p95 4,5 ms · max 18,5 ms | Median **83,9 ms** · p95 86,1 ms |
| Neue Notiz A → Datei im Vault von B (n=20) | Median 3,4 ms · p95 11,3 ms | Median 164 ms · p95 220 ms |
| Anhang 5 MiB, zufällige Bytes (n=3) | Median 87 ms | Median 426 ms |
| Erstabgleich: neues Gerät mit leerem Vault holt 1026 Dateien (1000 Notizen + 15 MiB Anhänge) | 1,8 s | 28,4 s |
| Server-RSS nach dem Erstabgleich | 21,7 MiB | 19,3 MiB |

Einordnung:
- Tippen ist praktisch nur durch das Netz begrenzt. Bei 80 ms RTT kommen ~4 ms Verarbeitung dazu, beide Plugins und der Server zusammen.
- Eine neue Notiz braucht zwei Wege (Index-Eintrag, dann Inhalt), daher etwa die doppelte Netzlaufzeit.
- Der Erstabgleich über eine langsame Leitung lud die Notizen damals weitgehend nacheinander (4 gleichzeitig). Seit dem 09.11. sind es 16, siehe [Optimierungen](#optimierungen-vom-2026-11-09-vorhernachher). Das betrifft nur die erste Verbindung eines neuen Geräts, danach werden nur Änderungen übertragen.

Ink Blocks (aus den E2E-Tests m06/m07): Ein fremder Strich ist schon **während des Schreibens** als „Geist“ mit Namensschild sichtbar. Der fertige Strich ersetzt den Geist ohne Wartezeit, mit älteren Ink-Blocks-Versionen (Stufe A) kommt er ~2 s nach dem Absetzen.

## Server unter Last

`protocol/loadtest.mjs` startet den echten Server und simuliert Clients direkt auf Protokollebene (ohne Obsidian). Jeder Client abonniert alle Notizen und bearbeitet alle 200 ms eine zufällige davon, dazu kommen Cursor-Updates (Awareness). Danach prüft der Test, ob alle Kopien identisch sind und ob ein frisch verbundener Client denselben Stand aus der Datenbank bekommt.

| Szenario | RSS Leerlauf | RSS nach Abonnieren | Bearbeitungen | RSS-Spitze | Konvergenz | RSS nach Entladen |
|---|---|---|---|---|---|---|
| 20 Clients × 50 Notizen, 30 s | 11,1 MiB | 14,6 MiB | 2980 (99/s) | **16,3 MiB** | ✓ 1000/1000 Kopien identisch | 13,9 MiB |
| 100 Clients × 200 Notizen, 30 s | 11,2 MiB | 27,2 MiB | 6800 (227/s) | **47,7 MiB** | ✓ 20 000/20 000 Kopien identisch | 34,8 MiB |

Bei 100 Clients verteilt der Server jede Bearbeitung an 99 andere, also rund 22 000 Nachrichten pro Sekunde. Der Lasttest-Client (ein einzelner Node-Prozess) war dabei der Engpass, nicht der Server.

Notizen, die niemand geöffnet hat, entlädt der Server nach 30 s aus dem RAM, und früher, sobald sie zusammen mehr als etwa 32 MiB belegen. Im Speicher liegt also nur, was gerade bearbeitet wird.

## Produktion

| | Wert |
|---|---|
| Vault | ~4600 Dateien, 560 MB (viele PDFs bis 57 MiB) |
| RAM des Containers | 5,9 MiB (davon 4,2 MiB anonym) |
| Container-Limit | `mem_limit: 128m` |
| Anhänge | werden gestreamt, nie ganz im RAM gepuffert (seit 0.3.1) |
| Admin-Oberfläche im Leerlauf | kein Datenverkehr (kein Polling, kein WebSocket) |

## Optimierungen vom 2026-11-09 (vorher/nachher)

Gemessen auf dem Entwickler-Laptop (nicht dem Messrechner oben, daher absolute Werte nicht mit den Tabellen oben
vergleichbar), jeweils derselbe Rechner, derselbe Server-Build, `node e2e/bench.mjs` mit dem alten
(`TANDEM_PLUGIN_DIR`) bzw. neuen Plugin-Build. Neu im Benchmark: Zeit für Anlegen + Hochladen, bis B alles hat,
Erstabgleich bis das neue Gerät C wirklich nichts mehr zu tun hat, und eine Inhaltsprüfung aller Notizen bei C.

| Messung (1000 Notizen) | vorher 0 ms | nachher 0 ms | vorher 40 ms je Richtung | nachher 40 ms je Richtung |
|---|---|---|---|---|
| A legt 1000 Notizen an, bis hochgeladen | 8,0 s | 5,9 s | 31,3 s | **8,3 s** |
| … bis B alle hat und fertig ist | 9,7 s | 6,1 s | 31,9 s | **8,9 s** |
| Erstabgleich neues Gerät (Dateien da) | 3,4 s | 2,5 s | 28,7 s | **6,2 s** |
| … bis C nichts mehr zu tun hat | 4,1 s | 2,7 s | **nie** (nach 600 s abgebrochen) | **6,3 s** |
| Inhalt aller Notizen bei C korrekt | ✓ | ✓ | – | ✓ |

| Messung (4000 Notizen, 0 ms, `NOTES=4000`) | vorher | nachher |
|---|---|---|
| A legt 4000 Notizen an, bis hochgeladen | 46,1 s | 34,3 s |
| … bis B alle hat und fertig ist | 58,4 s | 34,5 s |
| Erstabgleich neues Gerät (Dateien da) | 17,8 s | 11,4 s |
| … bis C nichts mehr zu tun hat | **nie** (nach 600 s abgebrochen) | 11,5 s |

Tastendruck, neue Einzelnotiz und Anhang sind unverändert (im Rahmen der Messstreuung).

**Endlosschleife beim Abgleich (Fehler, behoben):** Lud ein Abgleich ein Doc aus IndexedDB, meldete der DocManager
den gespeicherten Stand als Remote-Update; 250 ms später wurde derselbe Abgleich erneut eingeplant. Stand die
Warteschlange länger als die Nachlaufzeit (3 s) an, war das Doc bis dahin entladen und wurde wieder geladen – ohne
Ende. Diagnose mit 300 Notizen bei 40 ms je Richtung, gezählte Abos (Sync Step1) des neuen Geräts:

| | vorher | nachher |
|---|---|---|
| Abos nach dem Erstabgleich | wachsen um ~180 je 5 s, 60 s lang ohne Ende (488 → 2485) | 279, danach keine mehr |
| offene Hintergrundaufgaben | ~900 dauerhaft | 0 |

Das traf jedes Gerät, sobald viele Docs auf einmal abzugleichen waren (neues Gerät, viele Änderungen nach längerer
Offline-Zeit) und die Leitung langsam oder der Vault groß genug war: dauerhaft Netz- und Akkulast.

**Einzelmessungen (Node, `yjs` wie im Plugin):**

| | vorher | nachher |
|---|---|---|
| Vault-Index: 4600 Einträge einzeln von einem anderen Gerät empfangen, inkl. Konfliktprüfung je Änderung | 5228 ms | 721 ms (Rest = Yjs selbst) |
| Vault-Index: Scan mit 4600 unbekannten Dateien und 4600 Grabsteinen (Grabstein-Suche) | 1922 ms | 3 ms |
| Lokales Speichern des Index-Docs (4600 Einträge, ~1 MB): Kodieren je Speichervorgang | 17 ms, bis zu alle 400 ms | 17 ms, höchstens alle ~425 ms am PC; auf langsamen Geräten bis alle 4 s |

Was geändert wurde:
- **Vault-Index** führt Pfad → docId, Namenskonflikte und Grabsteine pro geändertem Schlüssel nach, statt bei jeder
  Änderung alles neu aufzubauen und linear zu suchen.
- **Abgleiche**: Notizen 16 gleichzeitig (warten fast nur aufs Netz), Anhänge weiter 4 (liegen ganz im Speicher).
  Ein schon wartender Abgleich desselben Docs wird nicht doppelt eingereiht.
- **Kein Selbst-Anstoßen**: Laden aus IndexedDB wird nicht erneut gespeichert; während eines Abgleichs lösen Laden und
  fremde Updates bis zum Arbeitsschritt keinen weiteren Abgleich aus (der Arbeitsschritt sieht sie ohnehin).
- **Scan** beim (Wieder-)Verbinden: Prüfung auf gespeicherte Grundlage parallel und nur einmal pro Sitzung je Doc
  (vorher bei jeder Rückkehr in die App ein IndexedDB-Zugriff je Notiz, nacheinander); neue Dateien parallel hashen.
- **Lokales Speichern** großer Docs seltener (Abstand = 25 × gemessene Kodierdauer, 400 ms bis 4 s); beim Wechsel in
  den Hintergrund wird sofort gespeichert.
- **Gelöschte Anhänge**: Verweisprüfung liest jede Notiz einmal pro Durchgang statt einmal je gelöschtem Anhang.

## Optimierungen vom 2026-12-22 (vorher/nachher)

„Vorher“ ist in den vorhandenen Tabellen dieses Abschnitts **0.10.1**. Der Vergleich mit 0.10.2 steht unter
[Gegenüber 0.10.2](#gegenüber-0102).

Endstand, altes Plugin mit altem Server (0.10.1) gegen neues Plugin mit neuem Server, gleicher Rechner, headless Obsidian,
`node e2e/bench-plugin.mjs <ms> <szenario>`. Die Werte sind Mediane, der Inhalt aller Notizen wurde nach jedem Lauf
geprüft und stimmte. „bis ruhig“ heißt: bis das Gerät nichts mehr zu tun hat.

| Messung | Läufe | vorher | nachher |
|---|---|---|---|
| 40 ms je Richtung: Erstabgleich 2000 Notizen (ms) | 2 | 11.399 | **4.548** |
| 40 ms je Richtung: Neustart danach bis ruhig (ms) | 2 | 15.740 | **288** |
| 40 ms je Richtung: Ordner mit 1000 Dateien löschen (ms) | 2 | 9.689 | **887** |
| 40 ms je Richtung: 100 offline geänderte Notizen, bis hochgeladen (ms) | 2 | 1.562 | **967** |
| 40 ms je Richtung: E2EE 1000 Notizen hochladen (ms) | 2 | 7.614 | **2.624** |
| 40 ms je Richtung: E2EE 1000 Notizen Erstabgleich (ms) | 2 | 4.435 | **2.560** |
| 0 ms: Start mit 5000 Notizen, Neustart bis ruhig (ms) | 3 | 383 | **72** |
| 0 ms: E2EE 1000 Notizen hochladen (ms) | 3 | 2.749 | 2.704 |
| 0 ms: E2EE 1000 Notizen Erstabgleich (ms) | 3 | 1.982 | 1.811 |
| 0 ms: Tastendruck in einer 1-MB-Notiz, Median (ms) | 3 | 12,70 | 12,78 |
| 0 ms: CPU je Taste in einer 1-MB-Notiz, Sender / Empfänger (ms) | 3 | 16,3 / 16,0 | 16,5 / 16,5 |

Tippen ist damit praktisch unverändert (höchstens wenige Prozent, im Bereich der Streuung). Bei einem Zwischenstand
des Plugins mit altem Server wurden außerdem gemessen (nicht am Endstand wiederholt): Tastendruck bei 1000 Notizen
3,57 → 3,55 ms (5 Läufe), Ordner mit 1000 Dateien löschen bei 0 ms 12.503 → 813 ms und mit lokalem Papierkorb
1.237 → 754 ms (je 3 Läufe). Bei 0 ms kam vorher in jedem Lauf ein Teil von 100 offline geänderten Notizen nie an.

Server (musl-Build, 4 Kerne, Median aus 3 Läufen, Lastprogramm `server/examples/bench.rs` ohne Obsidian):

| Messung | vorher | nachher |
|---|---|---|
| Tippen in Ruhe, p50 / p99 (ms) | 0,24 / 26,9 | **0,18 / 1,4** |
| Tippen beim Verdichten, p50 / p99 (ms) | 12,4 / 110 | **0,24 / 24** |
| Tippen beim Laden großer Docs, p50 / p99 (ms) | 4,7 / 30,8 | **0,22 / 0,8** |
| Tippen bei Sicherung, p95 (ms) | 46 | **0,32** |
| Erstabgleich nacheinander (Docs/s) | 387 | **30.500** |
| Erstabgleich, 8 Clients (Docs/s) | 3.060 | **131.000** |
| Schreiben, 8 Clients (Updates/s) | 7.950 | **12.530** |
| E2EE, 8 Clients (Updates/s) | 5.670 | **14.360** |
| Verteilen an 100 Clients (Nachrichten/s) | 381.000 | **763.000** |
| Awareness an 50 Clients (Nachrichten/s) | 159.000 | **2.970.000** |
| Catchup, p50 (ms) | 45 | **15,5** |
| `/api/file`, p50 (ms) | 19,4 | **0,19** |
| Admin-Seite übertragen (KB) | 1.853 | **487** |
| RSS mit 200 Verbindungen (MiB) | 34,4 | **12,5** |
| Tippen bei Dauer-Abgleich, p50 (ms) | 0,24 | 0,51 (bei ~50-mal mehr Abgleichen/s) |
| RSS-Spitze Admin-API (MiB) | 22,1 | 27,6 |
| Sicherungsdauer (ms) | 102 | 107 |
| Binärdatei (MB) | 10,51 | 11,17 |

Die Servermessungen sagen nichts über die gefühlte Geschwindigkeit in Obsidian: Sie messen Protokoll und Server ohne
Editor, Rendering und Plugin.

Was geändert wurde:
- **Server:** `TCP_NODELAY`, gebündelte Frames, geteilte Puffer, Sperre je Raum, eigene Leseverbindungen,
  WAL-Checkpoint im Hintergrund und eine vorkomprimierte Admin-Oberfläche.
- **Plugin:** Start ohne Neuabgleich, Abgleiche je nach Antwortzeit 4 bis 128 gleichzeitig (Beginn bei 16, nach
  gemessener Leitung bis 64), Ordner als
  Ganzes löschen; Datei beim Öffnen nicht
  mehr doppelt zusammenführen und Sequenznummer erst nach dem Verarbeiten speichern; IndexedDB-Zugriffe bündeln;
  offline geänderte Notizen gehen beim Verbinden wieder hoch (Abo erst mit geladenem Stand), Docs seltener speichern
  und Nachreichen parallel; Zusammenführen zeilenweise statt zeichenweise
  (kein doppelter, verschachtelter Text mehr, sehr verschiedene Fassungen blockieren nicht mehr);
  gelöscht und am selben Pfad neu angelegt übernimmt nicht den alten Inhalt; fremde Cursor höchstens einmal je Bild
  zeichnen, Blame nicht bei jeder Cursorbewegung neu, Rahmen um Formeln folgt der Größe.
- **Vollabgleich und Speicher am Server:** Nach dem Umstieg vergleicht jedes Gerät einmal im Hintergrund alle Notizen
  mit dem Server, in beide Richtungen, gedrosselt und nach einem Abbruch fortsetzbar. Die Portionen sind auf 64 Notizen
  begrenzt, damit der Server nicht zu viele Docs gleichzeitig im Speicher hält. Lokale Änderungen desselben Moments
  gehen als ein Paket an den Server; beim Beenden wird alles gemeinsam gespeichert.

### Gegenüber 0.10.2

Die Tabellen oben vergleichen 0.10.1 mit 0.11.0. Hier steht der Vergleich mit dem letzten Release 0.10.2. Gleicher
Rechner, headless Obsidian, Mediane aus 3 Läufen je Build, abwechselnd gemessen. Zeilen mit * stammen von einem
Zwischenstand vor der letzten Beschleunigung des Erstabgleichs (2 bis 3 Läufe). Der Inhalt aller Notizen stimmte
nach jedem Lauf. „bis ruhig“ heißt: bis das Gerät nichts mehr zu tun hat.

Plugin:

| Messung | 0.10.2 | 0.11.0 |
|---|---|---|
| 0 ms: Import 5000 Notizen (ms) | 7.156 | 7.559 |
| 0 ms: Start mit 5000 Notizen, Neustart bis ruhig (ms) | 116 | **74** |
| Ordner mit 1000 Dateien umbenennen, kurz danach löschen* | blieben beim anderen Gerät liegen (3 von 3 Läufen) | **nach etwa 1 s weg** |
| 0 ms: 1000 Notizen anlegen und hochladen* (ms) | 3.354 | 3.638 |
| 40 ms je Richtung: 1000 Notizen anlegen und hochladen (ms) | 3.246 | 3.434 |
| 0 ms: Erstabgleich 1026 Dateien* (ms) | 1.834 | 1.909 |
| 40 ms je Richtung: Erstabgleich 1026 Dateien (ms) | 2.220 | **2.027** |
| 40 ms je Richtung: Erstabgleich 2000 Notizen (ms) | 4.341 | **4.107** |
| 40 ms je Richtung: Neustart direkt nach dem Erstabgleich 2000 Notizen (ms) | 4.555 | **290** |
| 40 ms je Richtung: E2EE 1000 Notizen hochladen (ms) | 2.837 | 2.751 |
| 40 ms je Richtung: E2EE 1000 Notizen Erstabgleich (ms) | 2.333 | 2.319 |
| 40 ms je Richtung: 100 offline geänderte Notizen, bis hochgeladen (ms) | 952 | **862** |

Tippen, einzelne neue Notiz und Anhänge sind praktisch gleich schnell: bei 40 ms je Richtung Tastendruck 84,5 → 85,6 ms,
neue Notiz 165,6 → 166,3 ms, Anhang 5 MiB 418 → 420 ms. Viele Notizen auf einmal anlegen oder importieren dauert rund
6 % länger, weil neue Notizen zusätzlich gegen doppelte und verlorene Inhalte abgesichert sind. Der Erstabgleich ist 5 bis
9 % schneller; deutlich schneller ist der Neustart direkt danach.

Server (musl-Build, 4 Kerne, Median aus 3 Läufen, Lastprogramm `server/examples/bench.rs` ohne Obsidian):

| Messung | vorher | nachher |
|---|---|---|
| Tippen in Ruhe, p50 / p99 (ms) | 0,24 / 26,9 | **0,18 / 1,4** |
| Tippen beim Verdichten, p50 / p99 (ms) | 12,4 / 110 | **0,24 / 24** |
| Tippen beim Laden großer Docs, p50 / p99 (ms) | 4,7 / 30,8 | **0,22 / 0,8** |
| Tippen bei Sicherung, p95 (ms) | 46 | **0,32** |
| Erstabgleich nacheinander (Docs/s) | 387 | **30.500** |
| Erstabgleich, 8 Clients (Docs/s) | 3.060 | **131.000** |
| Schreiben, 8 Clients (Updates/s) | 7.950 | **12.530** |
| E2EE, 8 Clients (Updates/s) | 5.670 | **14.360** |
| Verteilen an 100 Clients (Nachrichten/s) | 381.000 | **763.000** |
| Awareness an 50 Clients (Nachrichten/s) | 159.000 | **2.970.000** |
| Catchup, p50 (ms) | 45 | **15,5** |
| `/api/file`, p50 (ms) | 19,4 | **0,19** |
| Admin-Seite übertragen (KB) | 1.853 | **487** |
| RSS mit 200 Verbindungen (MiB) | 34,4 | **12,5** |
| Tippen bei Dauer-Abgleich, p50 (ms) | 0,24 | 0,51 (bei ~50-mal mehr Abgleichen/s) |
| RSS-Spitze Admin-API (MiB) | 22,1 | 27,6 |
| Sicherungsdauer (ms) | 102 | 107 |
| Binärdatei (MB) | 10,51 | 11,17 |

Die Servermessungen sagen nichts über die gefühlte Geschwindigkeit in Obsidian: Sie messen Protokoll und Server ohne
Editor, Rendering und Plugin.

Was geändert wurde:
- **Server:** `TCP_NODELAY`, gebündelte Frames, geteilte Puffer, Sperre je Raum, eigene Leseverbindungen,
  WAL-Checkpoint im Hintergrund und eine vorkomprimierte Admin-Oberfläche.
- **Plugin:** Start ohne Neuabgleich, Abgleiche je nach Antwortzeit 4 bis 128 gleichzeitig (Beginn bei 16, nach
  gemessener Leitung bis 64), Ordner als
  Ganzes löschen; Datei beim Öffnen nicht
  mehr doppelt zusammenführen und Sequenznummer erst nach dem Verarbeiten speichern; IndexedDB-Zugriffe bündeln;
  offline geänderte Notizen gehen beim Verbinden wieder hoch (Abo erst mit geladenem Stand), Docs seltener speichern
  und Nachreichen parallel; Zusammenführen zeilenweise statt zeichenweise
  (kein doppelter, verschachtelter Text mehr, sehr verschiedene Fassungen blockieren nicht mehr);
  gelöscht und am selben Pfad neu angelegt übernimmt nicht den alten Inhalt; fremde Cursor höchstens einmal je Bild
  zeichnen, Blame nicht bei jeder Cursorbewegung neu, Rahmen um Formeln folgt der Größe.
- **Vollabgleich und Speicher am Server:** Nach dem Umstieg vergleicht jedes Gerät einmal im Hintergrund alle Notizen
  mit dem Server, in beide Richtungen, gedrosselt und nach einem Abbruch fortsetzbar. Die Portionen sind auf 64 Notizen
  begrenzt, damit der Server nicht zu viele Docs gleichzeitig im Speicher hält. Lokale Änderungen desselben Moments
  gehen als ein Paket an den Server; beim Beenden wird alles gemeinsam gespeichert.

### Gegenüber 0.10.2

Die Tabellen oben vergleichen 0.10.1 mit 0.11.0. Hier steht der Vergleich mit dem letzten Release 0.10.2. Gleicher
Rechner, headless Obsidian, Mediane aus 3 Läufen je Build, abwechselnd gemessen. Zeilen mit * stammen von einem
Zwischenstand vor der letzten Beschleunigung des Erstabgleichs (2 bis 3 Läufe). Der Inhalt aller Notizen stimmte
nach jedem Lauf. „bis ruhig“ heißt: bis das Gerät nichts mehr zu tun hat.

Plugin:

| Messung | 0.10.2 | 0.11.0 |
|---|---|---|
| 0 ms: Import 5000 Notizen (ms) | 7.156 | 7.559 |
| 0 ms: Start mit 5000 Notizen, Neustart bis ruhig (ms) | 116 | **74** |
| Ordner mit 1000 Dateien umbenennen, kurz danach löschen* | blieben beim anderen Gerät liegen (3 von 3 Läufen) | **nach etwa 1 s weg** |
| 0 ms: 1000 Notizen anlegen und hochladen* (ms) | 3.354 | 3.638 |
| 40 ms je Richtung: 1000 Notizen anlegen und hochladen (ms) | 3.246 | 3.434 |
| 0 ms: Erstabgleich 1026 Dateien* (ms) | 1.834 | 1.909 |
| 40 ms je Richtung: Erstabgleich 1026 Dateien (ms) | 2.220 | **2.027** |
| 40 ms je Richtung: Erstabgleich 2000 Notizen (ms) | 4.341 | **4.107** |
| 40 ms je Richtung: Neustart direkt nach dem Erstabgleich 2000 Notizen (ms) | 4.555 | **290** |
| 40 ms je Richtung: E2EE 1000 Notizen hochladen (ms) | 2.837 | 2.751 |
| 40 ms je Richtung: E2EE 1000 Notizen Erstabgleich (ms) | 2.333 | 2.319 |
| 40 ms je Richtung: 100 offline geänderte Notizen, bis hochgeladen (ms) | 952 | **862** |

Tippen, einzelne neue Notiz und Anhänge sind praktisch gleich schnell (im Bereich der Streuung): 0 ms Tastendruck
4,1 → 4,1 ms, neue Notiz 4,2 → 4,3 ms, Anhang 5 MiB 105 → 98 ms; bei 40 ms je Richtung 84,4 → 84,2 ms,
165,5 → 165,9 ms und 425 → 431 ms. Der Erstabgleich braucht damit etwa gleich lang wie in 0.10.2; deutlich schneller
ist der Neustart direkt danach, und viel schneller verschwindet ein umbenannter und kurz danach gelöschter Ordner.

Server (musl-Build, 4 Kerne, Median aus 3 Läufen, `server/examples/bench.rs` ohne Obsidian; nebenher liefen andere Tests):

| Messung | 0.10.2 | 0.11.0 |
|---|---|---|
| Tippen in Ruhe, p50 / p99 (ms) | 0,22 / 25,4 | **0,17 / 8,8** |
| Tippen beim Verdichten, p50 / p99 (ms) | 16,7 / 84 | **0,22 / 24** |
| Tippen beim Laden großer Docs, p50 / p99 (ms) | 5,0 / 35,7 | **0,19 / 3,1** |
| Tippen bei Sicherung, p50 / p95 (ms) | 2,1 / 49,2 | **0,16 / 0,59** |
| Erstabgleich nacheinander (Docs/s) | 387 | **29.829** |
| Erstabgleich, 8 Clients (Docs/s) | 3.055 | **133.127** |
| Schreiben, 8 Clients (Updates/s) | 8.033 | **12.200** |
| Verteilen an 100 Clients (Zustellungen/s) | 431.798 | **796.613** |
| Awareness an 50 Clients (Zustellungen/s) | 163.186 | **3.288.083** |
| RSS mit 200 Verbindungen (MiB) | 36,3 | **13,0** |
| Sicherungsdauer, p50 (ms) | 104,5 | 109,4 |

Speicherspitze, wenn Geräte 20.000 Notizen (je 6,4 KB) durchgehen, vor und nach der Speichergrenze (Median aus 5 Läufen):
ein Gerät 752 → **44 MiB** (0.10.2: 751, ein Lauf), drei Geräte gleichzeitig 753 → **62 MiB**. Mit drei Geräten sinkt dabei der Durchsatz
(16.381 → 9.553 Docs/s), weil der Server Docs öfter neu lädt.

## Selbst messen

```bash
cd plugin && npm ci && npm run build && cd ..
node e2e/bench.mjs 0          # Ende-zu-Ende lokal          (KEYS=100 NOTES=1000 als Vorgabe)
node e2e/bench.mjs 40         # mit 40 ms Verzögerung je Richtung
NOTES=4000 KEYS=10 node e2e/bench.mjs 0   # großer Vault
TANDEM_PLUGIN_DIR=/pfad/zu/altem/build node e2e/bench.mjs 0   # Vergleich mit einem anderen Plugin-Build
node protocol/loadtest.mjs 20 50 30      # Clients, Notizen, Sekunden
node protocol/loadtest.mjs 100 200 30
node e2e/bench-plugin.mjs 0 alle         # Start, Ordner, offline, E2EE usw. (NOTES=5000, KEYS=60)
TRASH=local node e2e/bench-plugin.mjs 0 folder        # Papierkorb wie eine normale lokale Installation
TANDEM_PLUGIN_DIR=/pfad/zu/altem/build node e2e/bench-plugin.mjs 40 fresh,offline
OUT=e2e-out/lauf.json node e2e/bench-plugin.mjs 0 warm
cd server
cargo build --release && cargo build --release --example bench
taskset -c 4-7,12-15 target/release/examples/bench --a /pfad/alt --b /pfad/neu --runs 3 --pin 0-3
```

`e2e/bench.mjs` braucht Obsidian unter `/usr/lib/obsidian/app.asar` und `electron43` (wie alle E2E-Tests). Die Ergebnisse landen zusätzlich als JSON in `e2e-out/bench-<ms>ms.json`.
