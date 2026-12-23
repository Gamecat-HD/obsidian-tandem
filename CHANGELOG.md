# Änderungen

## 0.11.0

- **Plugin und Server gemeinsam auf 0.11.0 aktualisieren:** Tandem verbindet nur gleiche Versionen.
- **Hinter einem Reverse-Proxy `TANDEM_TRUSTED_PROXIES` setzen:** siehe [docs/INSTALL.md](docs/INSTALL.md).

### Behoben (Datensicherheit)

- Beim Zusammenführen mit veralteter Grundlage entsteht kein doppelter, verschachtelter Text mehr. Auch sehr verschiedene Fassungen blockieren das Zusammenführen nicht mehr.
- Füllen zwei Geräte dasselbe leere Feld aus, bleiben beide Zeilen stehen, statt zu einem Wert zu verkleben. Zahlen verkleben nicht mehr. Eigenschaften am Notizanfang stehen nie doppelt da (bei Widerspruch gilt der Wert aus dem gemeinsamen Stand).
- Offline geänderte Notizen werden beim Verbinden wieder vollständig hochgeladen.
- Früher liegen gebliebene eigene und verpasste fremde Änderungen werden nach dem Update einmalig im Hintergrund nachgeholt. Dafür vergleicht jedes Gerät einmal alle Notizen mit dem Server, in beide Richtungen, gedrosselt und nach einem Abbruch fortsetzbar. Bei 2000 Notizen und 40 ms je Richtung dauert das rund 15 s.
- Eine gelöschte und gleich danach am selben Ort neu angelegte Notiz bekommt nicht mehr den alten Inhalt. Das gilt auch, wenn eine Notiz ersetzt wird, während das Löschen noch läuft.
- Legen zwei Geräte fast gleichzeitig dieselbe Notiz an, bleiben beide Fassungen erhalten. Wird eine neue Notiz gleich nach dem Anlegen geändert, entstehen keine doppelten Docs.
- Legt ein anderes Programm (Git, Syncthing) eine Datei an, bevor sie geholt ist, entstehen keine doppelten Zeilen. Füllt eine Vorlage eine neu angelegte Notiz, bleibt die Fassung des anderen Geräts erhalten.
- Antwortet der Server nicht, wird eine Notiz nicht mehr leer geöffnet oder überschrieben. Unvollständiges und Fehlgeschlagenes wird wiederholt.
- Lehnt der Server eine Änderung ab, bleibt sie vorgemerkt und wird später erneut gesendet. Die Pause wächst, statt im Kreis zu laufen.
- Lässt sich eine Datei auf einem Gerät nicht anlegen, gibt es einen Hinweis, und der übrige Abgleich läuft weiter.
- Ein Lesefehler der lokalen Datenbank blockiert eine Notiz nicht mehr bis zum Neustart. Wird eine Notiz von außen umbenannt, wird sie sofort neu abgeglichen.
- Nach dem Update über den Knopf in den Einstellungen verbindet sich das Plugin sofort. Bisher meldete es bis zum Neustart von Obsidian die alte Version und wurde vom Server abgelehnt.
- Der Rahmen um Formeln passt sich der Größe an.
- Sicherungen erscheinen erst, wenn sie vollständig gespeichert sind. Reste nach einem Absturz werden beim Start gelöscht.
- Nach dem Löschen eines Vaults bleiben keine Versionsstände zurück.
- Beim Einschalten der Verschlüsselung wird kein Klartext mehr aus geöffneten Dateien gespeichert.
- **Große Tabellen:** Eine neue Spaltenbreite ersetzt ab etwa 150 Zeilen nicht mehr die ganze Tabelle. Was andere gleichzeitig in eine Zelle tippen, bleibt in der Zelle.
- **Ink:** Fehlt mitten in einer `.ink`-Datei ein Stück, wird sie wieder abgelehnt. Seit 0.10.2 konnten dabei Striche bei allen Teilnehmern gelöscht werden. Gültige Dateien anderer Programme (andere Schlüsselreihenfolge oder Zahlenschreibweise) werden weiter übernommen.
- **Letzte Zeichen:** Kam eine Änderung genau beim Schließen einer Notiz an, fehlte sie in der Datei, bis die Notiz wieder geöffnet oder geändert wurde. Jetzt wird nach dem Schließen noch einmal abgeglichen.
- **Server:** Ein Update, das auf seinen Vorgänger wartet, geht nach einem Speicherfehler nicht mehr verloren.

### Schneller

- Der Start mit 5000 Notizen dauert 116 → 74 ms. Der Neustart direkt nach dem Erstabgleich mit 2000 Notizen bei 40 ms je Richtung dauert 4,6 → 0,29 s. Der Erstabgleich selbst ist etwas schneller (2000 Notizen bei 40 ms je Richtung: 4,3 → 4,1 s).
- Ordner werden als Ganzes gelöscht. Wird ein Ordner umbenannt und kurz danach gelöscht, sind die 1000 Dateien beim anderen Gerät jetzt nach etwa 1 s weg; in 0.10.2 blieben sie dort liegen (3 von 3 Läufen).
- Tippen, eine einzelne neue Notiz und Anhänge sind gleich schnell. Viele Notizen auf einmal anlegen oder importieren dauert rund 6 % länger.
- Getipptes kommt bei den anderen auch dann ohne spürbare Hänger an, wenn der Server gerade sichert, verdichtet oder große Notizen lädt.
- Der Server braucht weniger Speicher je Verbindung und liefert die Admin-Oberfläche kleiner. Gehen Geräte den ganzen Vault durch (Erstabgleich, einmaliger Abgleich nach dem Update), bleibt sein Speicher begrenzt: Bei 20 000 Notizen sind es rund 45 statt 750 MiB.
- Der Erstabgleich startet je nach Leitung mit mehr gleichzeitigen Notizen (bis 64), gleicht bis zu 128 gleichzeitig ab und bündelt lokale Schreibzugriffe.
- Lokale Änderungen desselben Moments gehen als ein Paket an den Server. Beim Beenden wird alles gemeinsam gespeichert.

### Sicherheit

- In der Admin-Oberfläche gesperrte oder entfernte Geräte verlieren sofort alle Rechte, auch wenn sie die Trennung ignorieren. Beim Trennen wird die Verbindung zuerst geschlossen und dann die Rechte genommen; so gibt es kein falsches „kein Zugriff“ mehr.
- **Anmeldung nur mit Passkey:** Unter „Konto“ → Passkeys lässt sich der Code aus der Authenticator-App als Ausweichweg abschalten. Dann ist nach dem Passwort nur noch ein Passkey möglich. Eine Phishing-Seite, die Passwort und Code abfängt, kommt nicht mehr hinein.
- Einschalten geht nur mit Passkey; den letzten Passkey kann man erst nach dem Ausschalten entfernen. Notfall: `tandem-server admin setup <kennung>` setzt den Zugang samt Schalter zurück.
- **Erneute Bestätigung für kritische Aktionen:** Passkey hinzufügen/entfernen, „Nur Passkey“ umschalten, Schnittstelle anlegen, Token neu erzeugen, Person als Schnittstelle übernehmen, Einladungscode erzeugen, andere Sitzungen beenden und Sicherung herunterladen verlangen eine Bestätigung, die höchstens 10 min alt ist (Anmeldung zählt).
- Sonst fragt die Oberfläche im Dialog „Aktion bestätigen“ nach Passwort und Code oder Passkey und führt die Aktion danach aus.
- Eine gestohlene, offene Sitzung kann so keine Passkeys, Tokens oder Datenbank-Kopien mehr unbemerkt erzeugen.
- API: 403 mit `code: "reauth_required"`, neue Routen `/admin/api/reauth*` und `/admin/api/passkey-only` (siehe [docs/ADMIN.md](docs/ADMIN.md)). Die Datenbank bekommt dafür die Spalten `admins.passkey_only` und `admin_sessions.auth_at` (automatische Migration).
- **Backup-Download ohne Zugangsdaten:** Eine heruntergeladene Sicherung (`.db` über `/admin/api/backups/{name}/download`) enthält keine TOTP-Geheimnisse, Passwort-Hashes, Sitzungen, Geräte-/Dienst-Tokens oder offenen Setup- und Einladungscodes mehr.
- Vault-Daten bleiben vollständig; die Sicherungen auf dem Server bleiben unverändert. Die Admin-Oberfläche weist beim Download darauf hin.
- **Client-IP nur noch von vertrauten Proxys:** Bisher übernahm der Server `CF-Connecting-IP`/`X-Real-IP`/`X-Forwarded-For` ungeprüft. Wer den Server am Proxy vorbei erreichte, konnte so die Fehlversuchs-Bremse umgehen und falsche IPs ins Audit-Log schreiben.
- Jetzt zählt die Adresse der Verbindung. Header wertet der Server nur aus, wenn die Verbindung von einem Proxy aus `TANDEM_TRUSTED_PROXIES` kommt (IPs/CIDRs, `private`, `cloudflare`), `X-Forwarded-For` von rechts gelesen; der Header ist mit `TANDEM_CLIENT_IP_HEADER` wählbar.
- Sonst laufen alle Anfragen unter der Proxy-Adresse und teilen sich die IP-Bremse; der Server warnt im Log. Beispiel: `TANDEM_TRUSTED_PROXIES=private,cloudflare` für Cloudflare → NPM. Details: [docs/INSTALL.md](docs/INSTALL.md).
- **Keine Aussperrung durch Fremde:** Falsche Passwörter sperren ein Admin-Konto nicht mehr (bisher 15 min bis 24 h, auslösbar von jedem, der die Kennung kannte).
- Stattdessen wird die Kennung nach 5 Fehlern gebremst (2 s je Versuch, einzeln); das richtige Passwort kommt immer durch. Die Sperre gilt nur noch für Fehlversuche beim zweiten Faktor.
- Unbekannte Kennungen und bestehende Konten antworten gleich (vorher verriet „429 … in N min“ die Kennung).
- **Begrenzte Tabellen und Audit-Log:** Fehlversuchs-Zähler je IP (Admin, Einladungscodes) speichern nur gültige IP-Adressen und höchstens 10 000 Einträge.
- Im Audit-Log haben Fehlversuche ein eigenes Kontingent (1000) neben 5000 Admin-Aktionen; Fehlversuche mit unbekannter Kennung kommen nur ins Server-Log.

### Admin-Oberfläche

- Die Oberfläche unter `/admin/` läuft jetzt mit Lumivy (Rust/WASM, Quellen in `server/admin-ui/`) statt JavaScript. Verhalten, Texte und API-Aufrufe bleiben gleich.
- `/admin2/` leitet dauerhaft auf `/admin/` um.

### Installation/Deploy

- `deploy/redeploy.sh` holt bei jedem Fehler, bei Strg+C und bei Verbindungsabbruch den alten Container zurück. Bisher blieb der Server aus, wenn sich der neue Container nicht anlegen ließ.
- Der neue Container wird vor dem Stoppen des alten angelegt; Reste eines früheren Deploys brechen vor jeder Änderung ab.
- Das Docker-Image baut die Admin-Oberfläche selbst (WASM-Stufe). Lumivy kommt von crates.io.

## 0.10.2

- **Plugin deutlich schneller:**
  - **Lokaler Speicher (`LocalStore` / `DocManager`):** Schlüsselbestand beim Öffnen im RAM (0 IndexedDB-Transaktionen bei fehlenden Docs), gebündelte Schreib-Transaktionen, kein doppeltes Kodieren/Speichern beim Entladen, und `based`-Cache + gebündeltes `hasBaseMany()` beim Start-Scan.
  - **Massen-Upload & Erstabgleich:** 64 parallele Notiz-Abgleiche (vorher 16), sofortiges Hochladen neuer lokaler Klartext-Notizen ohne leeres Step1/Step2-Warten und ohne Mehrfach-Lesen, gebündeltes `binder.refresh()`. Im 40-ms-Benchmark sinkt der Upload-Nachlauf bei 500 Notizen von 2,0 s auf 0,2 s und der Erstabgleich von 3,5 s auf 1,4 s.
  - **VaultIndex:** Einzeldatei-Umbenennen/-Löschen in O(1) statt linearem Scan über alle Einträge.
  - **Editor, Blame & Präsenz:** `hiddenCarets` ohne Layout-Reflow im Fließtext, `Intl.DateTimeFormat`- und Tooltip-Cache in Blame, fremde Cursor-Bewegungen invalidieren `AuthorLookup` nicht mehr, kein 1,5-s-Leerlauf-Polling in `Presence`, gecachter Gerätename.
  - **Ink, Diff/Merge & Verweise:** Append- und Zeilen-Schnellpfad für `.ink`-Dateien, zeilenbasiertes `smartDiff()` + lineares `rebaseEdits()`/`applyEdits()`, parallele Verweisprüfung mit Regex-Vorfilter.
- **Server:** Verwaiste Räume (Update ohne Abo) werden nach der Nachlaufzeit entladen; Schließen bei vollem Client-Kanal geht nicht mehr verloren (`Notify`); Dependency-Updates (`yrs` 0.28.2).
- **Plugin und Server zusammen aktualisieren:** Beide tragen die Version 0.10.2.

## 0.10.1

- **Lizenz:** Tandem wird jetzt unter **AGPL-3.0-or-later** veröffentlicht; der vollständige Lizenztext steht in `LICENSE`. Keine funktionalen Änderungen gegenüber 0.10.0.
- **Plugin und Server zusammen aktualisieren:** Beide tragen die Version 0.10.1, da Tandem nur identische Plugin-/Server-Versionen verbindet. Bestehende Vault-Daten und das Protokoll bleiben unverändert.

## 0.10.0

Das Plugin ändert sich nur in der Versionsnummer. Es muss trotzdem aktualisiert werden, weil Plugin und Server dieselbe Version haben müssen.

- **Schnittstellen im Admin:** Dienste der [Lese-API](docs/LESE-API.md) (z. B. die Lernplattform) haben eine eigene Ansicht und stehen nicht mehr zwischen Personen und Geräten. Anlegen mit Name und Vaults, der Token erscheint direkt (ohne Einladung und `curl`), dazu „Token neu erzeugen“, Sperren, Vault-Zugriff und der Zustand: Feed verbunden oder zuletzt gelesen. Dienste dürfen nur lesen, bekommen keine Einladungen und werden am WebSocket abgewiesen. Eine bisher als Person angelegte Schnittstelle übernimmt man im Menü der Person mit „Als Schnittstelle übernehmen“, ihr Token bleibt dabei gleich.
## 0.9.1

Das Plugin ändert sich nur in der Versionsnummer. Es muss trotzdem aktualisiert werden, weil Plugin und Server seit 0.8.2 dieselbe Version haben müssen.

- **Offizielle Lese-API für andere Dienste** ([docs/LESE-API.md](docs/LESE-API.md)): Neu ist der Änderungs-Feed `GET /api/changes/<space>` (Server-Sent Events). Nach dem Verbinden meldet er alles, was seit `?since=<seq>` geändert wurde, danach laufend jede Änderung. Die Ereignis-ID ist die Sequenz des Space, deshalb setzt ein neuer Verbindungsaufbau per `Last-Event-ID` genau dort wieder an. Zusammen mit `/api/files` und `/api/file` ist das die „Lese-API v1“. Sie hängt nicht an der Plugin-Version und ändert sich nur abwärtskompatibel. Dienste wie die Lernplattform müssen das interne WebSocket-Protokoll damit nicht mehr nachbauen und brechen nicht mehr, wenn sich das Plugin ändert.
## 0.9.0

Am Server ändert sich nur die Versionsnummer. Er muss trotzdem mit ausgerollt werden, weil Plugin und Server seit 0.8.2 dieselbe Version haben müssen.

- **Blame schöner – der Text bleibt, wo er ist:** Statt einer breiten Spalte, die den Text zusammengeschoben hat, gibt es einen schmalen Farbbalken links vom Text. Name und Zeit („Nico · 3 Std.“) stehen im freien Rand, eigene Zeilen als „Du“. Ist kein Platz im Rand (Handy, schmales Fenster), steht die Angabe dezent am Ende der Zeile mit dem Cursor. Text unbekannter Herkunft bekommt nur einen gepunkteten Balken statt „?“. Überfahren zeigt wie bisher Gerät, Zeit und weitere Beteiligte.
- **Blame in Ink Blocks:** Mit Ink Blocks ab 0.7.0 bekommt jeder Strich einen weichen Schein in der Farbe der Person, die ihn gezeichnet hat. Oben rechts steht eine Legende (wer, wann zuletzt). Fährt man mit Maus oder Stift über einen Strich, erscheinen Name, Gerät und Zeit. Test `m23`.
- **Weniger Daten, weniger Rechenarbeit:** Das Format im Doc ist kompakter (`tandem:p`/`tandem:a`/`tandem:t`): Zeitmarken ohne clientID, Sekunden als kleine Ganzzahl, und neue Marken nur nach einer Schreibpause oder alle 10 Minuten. Statt ~27 Byte pro Minute Schreiben kostet Blame jetzt unter 4 Byte. Die Zuordnung wird zwischengespeichert und nur nach einer Tipppause (spätestens alle 2 s) neu berechnet; gezeichnet wird nur der sichtbare Bereich. Daten aus 0.8.0 werden weiter gelesen.
- **„Wer zuletzt?“ stimmt auch beim gleichzeitigen Schreiben:** Wer nach Änderungen anderer schreibt, bekommt eine Zeitmarke, die immer danach liegt (logische Uhr). Auch wenn die Uhr eines Geräts falsch geht.
## 0.8.2

**Server und Plugin müssen jetzt dieselbe Version haben.** Plugin und Server immer zusammen aktualisieren.

- **Server bedient nur das passende Plugin:** Das Plugin meldet beim Verbinden seine Version (`tandem-plugin/<version>` im HELLO, Header `X-Tandem-Client` bei HTTP). Der Server lehnt jedes Plugin ab, dessen Version nicht genau seiner eigenen entspricht. Das betrifft auch alle Plugins vor 0.8.2, die noch keine Version senden. Andere Clients wie die Lernplattform melden sich mit eigener Kennung und sind davon nicht betroffen. Die Lese-API braucht keine Kennung.
- **Plugin:** Lehnt der Server die Version ab, zeigt die Statusleiste „Plugin-Version passt nicht“, ein Hinweis nennt die Server-Version, und Tandem verbindet sich nicht ständig neu. Unter Einstellungen → Tandem → Version steht dann „Auf <Server-Version> aktualisieren“. Das gilt auch, wenn der Server älter ist als das Plugin. Plugins vor 0.8.2 zeigen nur „offline“ und versuchen es alle 30 s erneut. Sie lassen sich über „Nach Updates suchen“ aktualisieren.
- Protokoll: optionales Feld `client` am Ende von HELLO, Fehlercode 505. Test `m19`.

## 0.8.1

Nur das Plugin hat sich geändert; der Server muss nicht neu ausgerollt werden.

- **Neues Gerät wurde nie fertig:** Mussten viele Notizen auf einmal abgeglichen werden (neues Gerät, lange offline), lief der Abgleich in einer Endlosschleife: Laden aus dem Gerätespeicher zählte als fremde Änderung und stieß den nächsten Abgleich an. Bei rund 1000 Notizen mit etwas Latenz – und bei 4000 Notizen sogar lokal – kam ein neues Gerät nie zur Ruhe. Jetzt: 1000 Notizen bei 40 ms Latenz in ~6 s statt nie.
- **Schnellerer Abgleich:** Notizen werden 16 gleichzeitig abgeglichen (Anhänge weiterhin 4), doppelte Aufträge zusammengefasst, beim Start wird parallel gehasht, und die Prüfung „schon abgeglichen“ läuft nur einmal pro Sitzung statt bei jedem Wiederverbinden (mobil: jedes Zurückholen der App). Anlegen + Hochladen von 1000 Notizen bei 40 ms Latenz: 31 s → 8 s.
- **Datei-Index:** Wird pro geänderter Datei nachgeführt statt bei jeder Änderung komplett neu aufgebaut (4600 Einträge: 5,2 s → 0,7 s).
- **Weniger Schreiblast:** Große Docs werden seltener lokal gesichert (je nach Gerät bis 4 s, beim Wechsel in den Hintergrund sofort); der Datei-Index bleibt bei 400 ms.
- Prüfung „gelöschter Anhang noch verwendet“ liest jede Notiz nur noch einmal pro Schub.
- Namenskonflikt (gleicher Pfad auf zwei Geräten offline angelegt): kein Abgleich mehr auf der Datei, die gerade umbenannt wird.

Messwerte: `docs/PERFORMANCE.md`.

## 0.8.0

Nur das Plugin hat sich geändert; der Server muss nicht neu ausgerollt werden.

- **Blame: Wer hat welche Zeile geschrieben?** Wie `git blame`: Eine Spalte links neben dem Text zeigt pro Zeile, wer sie zuletzt geändert hat und wann („Nico · vor 3 Std.“), mit einem Balken in der Farbe der Person. Überfahren zeigt Gerät, genaue Zeit und wer in der Zeile sonst noch etwas geschrieben hat. Ein- und ausschalten über den Befehl „Tandem: Blame ein/aus“ oder in den Einstellungen. Die Angaben stehen im jeweiligen Doc (`tandem:authors`, `tandem:marks`), reisen also mit und sind in verschlüsselten Vaults mit verschlüsselt. Erfasst wird ab dieser Version; älterer Text und Text von Geräten mit älterem Plugin erscheinen als „?“ (wer gerade online ist, wird über die Präsenz trotzdem erkannt). Änderungen an geschlossenen Dateien von außen (Claude Code, git, Ink Blocks) werden als „Datei von außen geändert“ markiert. Ist die Datei gerade offen, lädt Obsidian die Änderung selbst in den Editor, dann zählt sie wie Tippen. Test `m22`.

## 0.7.0

Nur das Plugin hat sich geändert; der Server muss nicht neu ausgerollt werden (Begleit-Dokumente der Live-API sind normale Docs mit der ID `<docId>-live`).

- **Warnung, wenn ein gelöschter Anhang noch verwendet wird:** Löscht jemand ein Bild oder PDF, das eine Notiz noch nutzt, erscheint auf allen Geräten ein Hinweis mit „Wiederherstellen“: wer gelöscht hat und welche Notizen betroffen sind. Ein Klick holt den Anhang auf alle Geräte zurück. Das gilt auch für Hintergründe von Ink-Blöcken. Die stehen in einem Codeblock, Obsidian erkennt sie nicht als Link, und die Datei wirkt ungenutzt. Unbenutzte Anhänge und ganze gelöschte Ordner lösen keinen Hinweis aus. Test `m21`.
- **Live-API für Partner-Plugins (`api.live`):** Zu jeder als Anhang synchronisierten Datei gibt es auf Wunsch ein Begleit-Dokument mit Präsenz. Partner tauschen Yjs-Updates als Bytes aus, jede Seite behält ihre eigene Yjs-Kopie. Erster Partner: [Zellwerk](https://github.com/Gamecat-HD/obsidian-zellwerk) – Excel-Tabellen live gemeinsam bearbeiten. Beschreibung: `docs/LIVE-API.md`. Test `m20`.
- **Keine Konfliktkopie, wenn der Partner zusammenführt:** Steckt die lokale Fassung einer Datei schon im Begleit-Dokument (`registerFileType(…).represented`), legt Tandem bei gleichzeitigen Änderungen keine Konfliktkopie an.
- **Änderung kurz nach einem Download ging verloren:** Wurde ein Anhang in den 2 Sekunden nach Tandems eigenem Schreiben erneut geändert (z. B. Excel-Datei aus einem anderen Programm), hat Tandem die Änderung ignoriert. Jetzt wird jede Änderung geprüft; der Upload vergleicht ohnehin den Hash und tut bei der eigenen Fassung nichts.
- Die Yjs-Warnung „Yjs was already imported“ erscheint nicht mehr, wenn Partner-Plugins eine eigene Yjs-Kopie mitbringen.

## 0.6.4

Nur das Plugin hat sich geändert; der Server muss nicht neu ausgerollt werden.

- **Bilder gehen beim Absturz nicht mehr mit kaputt:** Kleine Anhänge liefen bisher parallel zu einem großen. Beendete Android die App beim großen Download, starben die Bilder daneben mit, ohne dass Tandem es bemerkte. Jetzt läuft eine große Übertragung wirklich allein: Sie wartet auf laufende kleine, und neue kleine warten auf sie.
- **Abgebrochene Uploads werden nachgeholt:** Ein Upload wird jetzt vor dem Start als offen gespeichert, nicht erst bei einem Fehler. Stirbt die App mittendrin, lädt der nächste Abgleich die Datei erneut hoch. Vorher konnte ein geändertes Bild so ohne Meldung auf der alten Fassung hängen bleiben.
- **Halb geschriebene Downloads werden neu geladen:** Stirbt die App beim Schreiben eines Anhangs, galt die halbe Datei beim nächsten Start als lokale Änderung und konnte hochgeladen werden. Dann hätte sie die gute Fassung auf allen Geräten ersetzt. Jetzt merkt sich Tandem, welche Datei gerade geschrieben wird, und lädt sie nach einem Absturz neu, ohne Konfliktkopie.

## 0.6.3

Nur das Plugin hat sich geändert.

- **Cursor in Formeln und anderen gerenderten Blöcken:** Steht jemand mit dem Cursor in einer Formel (`$$ … $$` oder `$…$`), die bei dir gerendert ist, war der Cursor bisher unsichtbar. Jetzt wird die Formel in der Farbe der Person umrahmt, ihr Name steht darüber. Dasselbe gilt für alle anderen gerenderten Bereiche, etwa Callouts und Einbettungen. In Tabellen bleibt es beim genauen Cursor in der Zelle. Test `m18`.

## 0.6.2

Nur das Plugin hat sich geändert; der Server muss nicht neu ausgerollt werden.

- **Cursor in Tabellen:** Wer in der Live-Vorschau in einer Tabellenzelle tippt oder sich darin bewegt, wird bei den anderen jetzt an dieser Stelle angezeigt. Bisher blieb der Cursor an der letzten Position außerhalb der Tabelle stehen, weil Obsidian Zellen in einem eigenen Editor bearbeitet. Fremde Cursor erscheinen jetzt auch in der Zelle selbst. Vorher waren sie im Tabellen-Widget unsichtbar.
- **Gleichzeitig in einer Tabelle schreiben:** Beim Betreten einer Zelle schreibt Obsidian die ganze Tabelle neu. Tandem hat das bisher als „alles löschen und neu einfügen“ verschickt. Dadurch sprangen die Cursor anderer, und ihre gleichzeitigen Eingaben in der Tabelle konnten verloren gehen. Jetzt geht nur der echte Unterschied raus. Fremde Änderungen an der Trennzeile kommen so an, dass Obsidian den offenen Zell-Editor nicht mehr zerstört.
- API: `cursors(path)` liefert die Cursor der anderen als absolute Positionen. Test `m17`.

## 0.6.1

- **Keine Absturzschleife durch große Anhänge:** Auf Android beendete schon ein einzelner Download von über 50 MB die App, und beim nächsten Start ging es von vorn los. Anhänge ab 16 MiB werden jetzt einzeln übertragen. Wird die App dabei beendet, überspringt Tandem diese Fassung der Datei auf dem Gerät und meldet das. Erneut versuchen unter Einstellungen → Tandem. Der Download selbst bleibt dort bei dieser Größe noch unmöglich.
- **Uploads von Android:** Die Prüfung per HEAD wirft dort „IOException Stream closed“. Tandem lädt in dem Fall direkt hoch.

## 0.6.0

Ältere Plugins funktionieren weiter, nur die klare Meldung bei falschem Space braucht Plugin 0.6.0.

- **Geräte je Vault:** Ein Gerät gehört jetzt zu genau einem Vault. Zwei Vaults auf einem Rechner sind zwei Einträge, weil Anmeldung und Plugin-Einstellungen je Vault getrennt liegen. Neu in der Admin-Oberfläche: Tab **Geräte** im Vault, die Geräte einer Person nach Vault gruppiert, Einladungscodes für einen bestimmten Vault.
- **Weniger Rechte je Zugang:** Ein Token kommt nur noch an seinen Vault, nicht mehr an alle Vaults der Person. Bestehende Geräte binden sich beim nächsten Verbinden von selbst an den geöffneten Vault. Tokens, die nur die Lese-API nutzen, bleiben ungebunden, bis man sie zuordnet.
- **Vault löschen** entfernt auch seine Geräte und offenen Codes.
- **Gerätename:** Eine Änderung im Plugin erscheint jetzt auch in der Geräteliste des Admins.
- **Plugin:** Stimmt der eingetragene Space nicht mit dem Zugang überein, meldet Tandem das, statt „online“ zu zeigen und still nichts abzugleichen. Ein Code für einen anderen Space stellt den Vault nicht um.
- CLI: `invite <kennung> --space <vault>`, `token list` zeigt den Vault. Test `m16`.

## 0.5.0

**Plugin und Server müssen beide auf 0.5.0.** Ältere Plugins funktionieren mit Klartext-Vaults weiter, verschlüsselte Vaults lehnen sie ab.

- **Ende-zu-Ende-Verschlüsselung pro Vault:** Notizen, Dateinamen, Dateibaum, Anhänge, Cursor und Präsenz verlassen die Geräte nur verschlüsselt (AES-256-GCM, Schlüssel aus einer Passphrase per PBKDF2). Der Server sieht nur Chiffretext. Einrichten beim Anlegen des Vaults (Admin-Oberfläche oder `space add … --e2ee`), die Passphrase legt der Besitzer in Obsidian fest. Admin-Inhaltsansicht, Export und Lese-API gibt es für solche Vaults nicht. Siehe [docs/E2EE.md](docs/E2EE.md).
- **Update-Knopf:** Einstellungen → Tandem → Version prüft die GitHub-Releases, lädt `main.js`/`manifest.json`/`styles.css`, prüft sie gegen `SHA256SUMS` und lädt das Plugin neu. Einmal am Tag sucht Tandem still nach neuen Versionen.
- **Nur noch verschlüsselte Verbindungen:** Das Plugin lehnt `http://`-Serveradressen ab (außer `localhost`).
- **Admin-Anmeldung in zwei Schritten:** erst Kennung und Passwort, dann der 6-stellige Code oder ein **Passkey** (Fingerabdruck, Gesichtserkennung, Sicherheitsschlüssel). Passkeys lassen sich im Konto-Bereich hinzufügen.
- **Sicherheit:** Ein TOTP-Code kann auch bei zwei gleichzeitigen Anmeldungen nur einmal benutzt werden. Ein neuer Einrichtungslink löscht alte Passkeys.
- Neues Release-Skript `deploy/release.sh`, Tests `m14` (E2EE mit echten Obsidian-Instanzen) und `m15` (Admin-Anmeldung, Umgehungsversuche).
