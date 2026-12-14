# Änderungen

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
