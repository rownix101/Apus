![Apus-Symbol](../../icons/apus-128.png)

# Apus

[English](../../README.md) · [简体中文](README.zh-CN.md) · [繁體中文](README.zh-TW.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [Español](README.es.md) · [Français](README.fr.md) · **Deutsch** · [Português (Brasil)](README.pt-BR.md) · [Русский](README.ru.md)

Apus ist ein Prototyp eines Linux-Terminalemulators auf Basis von Rust und wgpu. Er benötigt eine Vulkan-fähige Grafikumgebung, Fontconfig (`libfontconfig.so.1`) und eine Festbreitenschrift. Für Chinesisch empfehlen wir Noto Sans CJK, für farbige Emojis Noto Color Emoji.

## Installation

Lade das Paket für deine Distribution von [GitHub Releases](https://github.com/rownix101/Apus/releases/latest) herunter. Prüfe mit `uname -m` die Architektur. Für `x86_64` wählst du `amd64`, für `aarch64` entsprechend `arm64`. Führe den passenden Befehl in einem Verzeichnis aus, das nur das gewählte Paket enthält.

| System | Installationsbefehl |
| --- | --- |
| Debian / Ubuntu | `sudo apt install ./apus_*.deb` |
| Fedora | `sudo dnf install ./apus-*.rpm` |
| Arch Linux / Arch Linux ARM | `sudo pacman -U ./apus-*.pkg.tar.zst` |

Zur Prüfung kannst du `SHA256SUMS` derselben Version herunterladen und `sha256sum --ignore-missing -c SHA256SUMS` ausführen. Starte `apus` nach der Installation über das Anwendungsmenü oder die Befehlszeile.

## Aus dem Quellcode starten

Benötigt wird eine stabile Rust-Toolchain mit Unterstützung für die Edition 2024.

```sh
cargo run --locked
# Oder ein Programm mit Argumenten angeben
cargo run --locked -- /bin/bash --noprofile --norc
```

Standardmäßig öffnet Apus deine Shell. Mit Mausrad oder Umschalt + Bild auf / Bild ab blätterst du im Verlauf. Tippen bringt dich ans Ende zurück. Unterstützt werden grundlegende Tastatureingaben, IME-Bestätigungen, ANSI-Farben, Echtfarben, chinesische Zeichen doppelter Breite und die Synchronisierung der Fenstergröße.

Vergrößere den Text mit `Ctrl++` oder `Ctrl+=`, verkleinere ihn mit `Ctrl+-` und setze ihn mit `Ctrl+0` zurück. Alternativ hältst du beim Scrollen mit Mausrad oder Touchpad `Ctrl` gedrückt. Der Zoom von 60 % bis 240 % gilt für alle Tabs und Bereiche des Fensters. Tableiste, Bereichstitel und Befehlspalette behalten ihre Größe.

Ziehe mit der linken Maustaste, um Text zu markieren. Ein Doppelklick wählt ein Wort, ein Dreifachklick die gesamte logische Zeile einschließlich automatischer Umbrüche. Ziehe weiter, um wort- oder zeilenweise zu erweitern. `Ctrl+Shift+C` kopiert in die Systemzwischenablage, `Ctrl+Shift+V` fügt im aktiven Bereich ein. Im Modus für geklammertes Einfügen werden mehrere Zeilen auf einmal übertragen. Ein Klick in den Text hebt die Auswahl auf. Bei Programmen mit Maussteuerung hältst du beim Ziehen, Doppel- oder Dreifachklick `Shift` gedrückt. `Ctrl+C` geht weiterhin an das Terminalprogramm.

Unter HTTP- und HTTPS-Links erscheint beim Überfahren eine Wellenlinie. Ein Linksklick öffnet den Standardbrowser, Ziehen markiert Text. Halte `Shift` gedrückt, um Links vorübergehend zu deaktivieren. Umgebrochene URLs und OSC-8-Weblinks werden unterstützt. Das Paket `xdg-utils` liefert das erforderliche `xdg-open`. Anwendungen mit eigener Maussteuerung verarbeiten Klicks selbst.

Neue Sitzungen setzen `TERM_PROGRAM=apus` und `TERM_PROGRAM_VERSION`, damit Fastfetch die aktuelle Build-Version im Feld Terminal anzeigen kann.

Textoberflächen mit aktivem Mausmodus wie Neovim mit `:set mouse=a` empfangen Klicks, Ziehbewegungen und Scrollereignisse von Mausrad und Touchpad. Antippen entspricht einem Linksklick, vertikales Wischen mit einem Finger dem Mausrad. Mit gedrückter Umschalttaste scrollst du im Verlauf. Ohne Mausmodus scrollt der normale Bildschirm im Verlauf. Auf dem Alternativbildschirm wandelt der alternative Scrollmodus die Bewegung in Pfeiltasten nach oben und unten um.

Mausrad und Seitenwechsel laufen standardmäßig über 140 ms weich aus. Pixelgenaues Scrollen folgt dem Touchpad direkt. Während der 100 ms nach Texteingabe, Rücktaste, Entf, Eingabe, Tab, IME-Bestätigung oder Einfügen folgt der Cursor sofort dem Echo. Pfeiltasten aktivieren die Animation direkt wieder. Der Cursor beschleunigt und bremst ab. Für eine Zelle braucht er 60 ms und legt in den ersten 30 ms etwa 65 % zurück. Weite Bewegungen und Zeilenwechsel dauern höchstens 110 ms. Wiederholtes Drücken in dieselbe Richtung erhält die Geschwindigkeit. Ändern Links, Rechts, Pos1, Ende oder Bildtasten den Inhalt, überblenden die Ansichten in 120 ms. Aus dem Verlauf kehren diese Tasten sanft ans Ende zurück, Tippen sofort. Nach den Animationen endet das fortlaufende Neuzeichnen.

## Shell-Befehle

Gib in einer von Apus gestarteten interaktiven Bash-, Zsh- oder fish-Sitzung `apus` und ein Leerzeichen ein. Tab ergänzt Unterbefehle, Designnamen oder Teilungsrichtungen. So wird `apus theme pa` mit Tab zu `apus theme paper`. Temporäre Sitzungsskripte laden die Vervollständigung, ohne deine Konfiguration zu ändern.

| Befehl | Funktion |
| --- | --- |
| `apus help` | Verwendung und Tastenkürzel anzeigen |
| `apus theme list` | Integrierte und eigene Designs auflisten |
| `apus theme paper` | paper für alle Fenster dieses Prozesses übernehmen und speichern |
| `apus split right` | Shell neben dem aufrufenden Bereich öffnen. Mögliche Richtungen sind `left`, `right`, `top` und `bottom` |
| `apus tab new` | Neuen Tab im aufrufenden Fenster öffnen |

`apus help` und `apus theme list` funktionieren auch in externen Terminals. Die übrigen Unterbefehle erreichen den laufenden Prozess über einen privaten Unix-Socket. `apus` allein startet eine neue Instanz. Für ein Programm mit dem Namen eines Unterbefehls gib den Programmpfad an.

## Designs

![Apus-Designauswahl mit Vorschau von midnight](../themes.png)

Öffne die Befehlspalette mit `Ctrl+Shift+P` oder einem Klick auf den Designnamen rechts in der Tableiste. `↑` / `↓` zeigen eine Vorschau im aktuellen Fenster. `Enter` oder ein Klick auf die Zeile übernimmt das Design für alle Fenster des Prozesses. `Esc` bricht ab. Bei geöffneter Palette gelangen Eingaben nicht zur Shell.

- `theme list` zeigt Designs mit Farbmustern.
- `theme paper` aktiviert das helle Design. Alternativ gibst du `theme pa` ein, ergänzt mit `Tab` und bestätigst mit `Enter`.
- `theme midnight` stellt das voreingestellte Dunkelblau wieder her. Weitere integrierte Designs sind `iris` in Violett, `pine` in Dunkelgrün und `ember` in warmem Braun.

Das Design bestimmt Tableiste, Bereichstitel, Standardfarben für Text und Hintergrund sowie die ersten 16 ANSI-Farben. Von Anwendungen gewählte Farben 16–255 und Echtfarben bleiben unverändert.

### Globale Konfiguration und automatisches Neuladen

Apus überwacht `~/.config/apus/config.toml` und `~/.config/apus/themes/`. Ist `$XDG_CONFIG_HOME` ein absoluter Pfad, liegt die Konfiguration unter `$XDG_CONFIG_HOME/apus/`. Speichern aktualisiert alle Fenster, während Shell und Programme weiterlaufen.

Beim Start richtet Apus vor dem Laden der Konfiguration die inotify-Überwachung ein. Im Leerlauf und beim Neuzeichnen nutzt es nur Designs im Speicher. Normales Speichern liest lediglich geänderte Dateien erneut. Ein ersetztes Verzeichnis oder eine überlaufende Ereigniswarteschlange löst einen neuen Suchlauf aus. Listen und Vervollständigung in Apus fragen die Designs des Prozesses per lokalem Socket ab. Externe Abfragen und `apus --check-config` lesen direkt vom Datenträger.

[config.toml](../config.toml) kennt drei optionale Felder. Lege die im Beispiel verwendete Datei [dusk.toml](../themes/dusk.toml) im benachbarten Unterverzeichnis `themes/` ab.

```toml
# ~/.config/apus/config.toml
theme = "dusk"
show_tabs = false
language = "auto"
```

- `theme` bestimmt das Startdesign. Änderungen wirken sofort. Ohne Angabe gilt die letzte per Palette oder Befehl gespeicherte Wahl, ersatzweise `midnight`. Manuelles Wechseln ändert die TOML-Datei nicht.
- `language` bestimmt die Sprache von Oberfläche, Befehlshilfe, Fehlermeldungen und Prüfzusammenfassung. Speichern aktualisiert die Anzeige ohne Änderung der Shell-Sprache. Folgende Werte stehen zur Auswahl. `zh-CN` (vereinfachtes Chinesisch), `zh-TW` (traditionelles Chinesisch), `en` (Englisch), `ja` (Japanisch), `ko` (Koreanisch), `es` (Spanisch), `fr` (Französisch), `de` (Deutsch), `pt-BR` (brasilianisches Portugiesisch), `ru` (Russisch).
  - Die Voreinstellung `auto` nutzt den ersten nicht leeren Wert aus `LC_ALL`, `LC_MESSAGES` und `LANG` in dieser Reihenfolge. Bei unbekannter Systemsprache erscheint Englisch. Eine explizit gewählte, nicht unterstützte Sprache führt zu einem Konfigurationsfehler.
  - Regionale Formen wie `ja_JP.UTF-8` und `es-419` sind möglich. `zh-TW`, `zh-HK` und `zh-MO` verwenden traditionelles Chinesisch, andere chinesische Regionen standardmäßig vereinfachtes Chinesisch. Explizites `zh-Hans` oder `zh-Hant` hat Vorrang vor der Region.
- `show_tabs` ist standardmäßig `true`. Mit `false` verschwindet die gesamte obere Zeile. Bereichstitel, Tab-Tastenkürzel und die Designauswahl per `Ctrl+Shift+P` bleiben verfügbar.

### Designdateien

Die [fünf integrierten Designs](../../themes/) und eigene Designs verwenden dasselbe TOML-Format. Die integrierten Designs werden beim Kompilieren eingebettet und benötigen keine zusätzlichen Dateien. Kopiere für Änderungen ein Design unter neuem Namen in dein Designverzeichnis oder erbe mit `base` die Palette und überschreibe nur einzelne Farben.

Speichere jedes Design in `themes/<name>.toml`. Namen bestehen aus 1–58 ASCII-Buchstaben, Ziffern, Bindestrichen oder Unterstrichen. Groß- und Kleinschreibung spielt keine Rolle. Integrierte Namen und `list` sind reserviert. Wechsle mit `apus theme dusk` oder prüfe die Farben mit `Ctrl+Shift+P` und übernimm Schrift, Größe und Animationen mit `Enter`.

```toml
# ~/.config/apus/themes/dusk.toml
base = "iris"
font = "monospace"
cell_width = 11

[colors]
background = "#161421"
foreground = "#e9e4f6"
accent = "#eab0ca"

[motion]
enabled = true
cursor_ms = 50
cursor_max_ms = 100
scroll_ms = 100
return_ms = 160
page_ms = 90
tab_ms = 120
```

- `base` legt das integrierte Basisdesign fest, standardmäßig `midnight`. Fehlende Farben werden geerbt. `[colors]` akzeptiert auch `bar`, `surface`, `muted` und ein `ansi`-Array in der Indexreihenfolge 0–15. Das Farbformat ist `"#RRGGBB"`.
- `font` ist standardmäßig `monospace`. Du kannst eine installierte Festbreitenschrift angeben. `fc-list : family` listet die Familien auf. `cell_width` reicht von 6 bis 24 physischen Pixeln, standardmäßig 10. Die Höhe skaliert proportional. `Ctrl+0` stellt die Designgröße wieder her.
- Zeiten in `[motion]` sind Millisekunden. `enabled = false` deaktiviert sämtliche Animationen und erhält das direkte Scrollen mit dem Touchpad. Die Standardwerte stehen unten.

| Feld | Standard | Wirkung |
| --- | ---: | --- |
| `cursor_ms` | 60 | Cursorbewegung um eine Zelle. 0 deaktiviert die Cursoranimation |
| `cursor_max_ms` | 110 | Höchstdauer weiter Cursorbewegungen, mindestens `cursor_ms` |
| `scroll_ms` | 140 | Mausrad und Seitenwechsel |
| `return_ms` | 180 | Rückkehr aus dem Verlauf ans Ende |
| `page_ms` | 120 | Überblenden beim Navigieren |
| `tab_ms` | 140 | Tab-Sortierung und Bewegung der Auswahlmarkierung |

### Konfiguration prüfen

`apus --check-config` prüft die Hauptkonfiguration und alle Designs ohne grafisches Fenster. Bei Fehlern erscheinen Pfad und Grund, bei Analysefehlern auch die Zeilennummer. Der Rückgabecode ist dann 1. Offene Fenster zeigen oben einen Hinweis, den `Esc` ausblendet. Fehlerhafte Dateien behalten ihre letzten gültigen Einstellungen. Nach Korrektur und Speichern verschwindet der Hinweis automatisch.

## Tabs, geteilte Bereiche und Fenster

Klicke auf `+` in der Leiste oder drücke `Ctrl+Shift+T` für eine neue Shell. Ein beim Start angegebenes Programm läuft nur im ersten Tab. `Ctrl+Tab` wechselt zum nächsten, `Ctrl+Shift+Tab` zum vorherigen Tab. `Alt+1` bis `Alt+9` wählen von links die Tabs 1–9. Fehlende Nummern ändern die Auswahl nicht. Klicke einen Bereich an, um ihn zu fokussieren. `Ctrl+Shift+W` schließt ihn.

- **Tableiste scrollen** Bei vielen Tabs kannst du über der Leiste mit Mausrad oder Touchpad horizontal oder vertikal scrollen. Die aktive Sitzung bleibt erhalten. Beim Wechsel per Tastatur wird der gewählte Tab sichtbar.
- **Größe ändern** Ziehe die senkrechte Trennlinie zwischen nebeneinanderliegenden oder die waagerechte zwischen übereinanderliegenden Bereichen. Verschachtelte Teilungen lassen sich unabhängig einstellen und behalten beim Ändern der Fenstergröße ihre Proportionen.
- **Vorübergehend maximieren** `Ctrl+Shift+Z` vergrößert den aktiven Bereich auf den gesamten Tab. Erneutes Drücken stellt die Aufteilung wieder her. Andere Sitzungen laufen weiter. Jeder Tab merkt sich den Zustand. Hinzufügen oder Entfernen eines Bereichs stellt die Aufteilung wieder her.
- **Fenster schließen** Die Schließen-Schaltfläche oder `Alt+F4` prüft sämtliche Tabs und Bereiche des Fensters. Bei Vordergrundprogrammen, Hintergrundaufgaben oder unklarem Ruhezustand der Shell erscheint ein Dialog mit vorausgewähltem Abbrechen. `Esc` kehrt zurück, `Tab` wählt Schließen und `Enter` bestätigt. Einzelne Tabs und Bereiche schließen wie bisher.
- **Tab schließen** Ein Klick auf `×` rechts beendet alle Terminals des Tabs einschließlich der geteilten Bereiche. Das Schließen eines Hintergrundtabs ändert den aktiven Tab nicht. Mit dem letzten Tab schließt auch das Fenster.
- **Teilen** Ziehe einen anderen Tab in das aktuelle Terminal und lasse ihn nahe einem der vier Ränder los. Eine halbtransparente Akzentfarbe zeigt die künftige Teilung, ein Rahmen den neuen Bereich oder die Gruppe. Weitere Tabs in bestehenden Bereichen erzeugen verschachtelte Teilungen.
- **Wiederherstellen und sortieren** Ziehe den Bereichstitel zurück in die Leiste, um einen eigenen Tab zu erhalten. Ziehe Tabs entlang der Leiste zum Sortieren. `Esc` bricht das Ziehen ab.
- **Abtrennen und zusammenführen** Außerhalb der Leiste siehst du im Fenster eine Teilungsvorschau. Ziehst du einen Tab oder Bereichstitel ganz heraus, folgt ein eigenes Fenster dem Zeiger. Loslassen behält es bei. In einem anderen Fenster desselben Prozesses fügt ein Ablegen auf der Leiste einen Tab hinzu, im Inhalt erzeugt es eine Teilung. Ein Tab bewegt die ganze Gruppe, ein Bereichstitel nur sein Terminal. Nach Verschieben des letzten Tabs schließt das leere Fenster.

Beim Verschieben bleiben PTY, Kindprozesse und Verlauf erhalten. Das Schließen eines Fensters beendet alle seine Terminals. Natives Wayland hat Vorrang. X11 verwendet globale Koordinaten. `APUS_BACKEND=x11` erzwingt X11 oder XWayland.

Unter Wayland verwendet fensterübergreifendes Ziehen lokale Koordinaten des Compositors. Das direkte Mitziehen erfordert `xdg_toplevel_drag_v1`. Ohne diese Erweiterung funktioniert das Ablegen in anderen Fenstern des Prozesses weiter, auf dem Desktop kann der Compositor es als Abbruch werten. `Ctrl+Shift+M` verschiebt den aktiven Bereich in die Tableiste des zuletzt verwendeten anderen Apus-Fensters.

## Datenfluss

1. `main.rs` sammelt Fensterereignisse über winit. alacritty_terminal verarbeitet die Ausgabe der Reihe nach im PTY-Thread. Doppelte Zeichenanforderungen pro Bild werden zusammengefasst, Protokollantworten direkt weitergeleitet.
2. `screen.rs` vergleicht Zeichen, Farben und Stile in den vom Terminal gemeldeten Bereichen und gibt die Sperre frei. Beim Scrollen rotiert das Ringraster und prüft den Inhalt, um unveränderte Zeilen wiederzuverwenden. Cursoranimationen markieren nur die alte und neue Position.
3. `font.rs` teilt bereits analysierte Schriften. Bis zu 4 Rayon-Threads verarbeiten umfangreiche neue Glyphenkonturen parallel. Atlasplätze werden in der Reihenfolge des ersten Auftretens vergeben. Fehlende Glyphen werden gebündelt hochgeladen.
4. Tableiste und Bereiche eines Fensters teilen die Compute-Pipeline zur Glyphenrasterung, führen aber eigene Atlanten. `raster.wgsl` bestimmt die schneidenden Kanten pro Rasterzeile und berechnet die Füllung nach der Nichtnull-Windungsregel mit 4×4 Subpixel-Abtastung. Der Deckungsgrad liegt in einem GPU-Speicherpuffer mit leerem Platz 0. Bei Standardgröße wächst der Atlas von 128 auf 8192 Plätze mit 20×22 Pixeln und 1 Byte je Pixel bis etwa 3.44 MiB. Farbbitmaps erhalten separaten Speicher.
5. `screen.rs` prüft auf x86-64 mit AVX2 oder ARM64 mit NEON Wiederholungen in Gruppen zu 8 Zellen und packt identische Nachbargruppen nur einmal. Ein direkt abgebildeter Glyphencache mit 512 Einträgen erspart bei Treffern den Hashzugriff. Unter 32 Zellen oder auf CPUs ohne diese Befehle läuft die skalare Variante. `gpu.rs` fasst benachbarte Rasteränderungen zusammen. Jede GPU-Zelle speichert Glyphen-ID, zwei Echtfarben und Stilbits in 8 Byte. Bei verstreuten Änderungen schreibt `scatter.wgsl` mehrere gemeinsam übertragene Teilstücke parallel ins Raster.
6. `display.wgsl` zeichnet geänderte Bereiche einer dauerhaften Textur neu. Die GPU kopiert sichtbare Zeilen ins Fensterbild. Vollständige Änderungen und Überblendungen zeichnen direkt das ganze Bild. Die normale Anzeige erfordert kein Zurücklesen des GPU-Speichers.

## Asynchrone CPU- und GPU-Pipeline

Bei der Voreinstellung `APUS_PIPELINE=auto` übernimmt ein eigener Thread Einreichung und Präsentation, sobald ein Bereich mindestens 128 Byte Rasterdaten hochlädt oder mindestens 16 Glyphen hinzufügt. Der Hauptthread kann Ereignisse verarbeiten, das nächste Bild erfassen und Glyphen vorbereiten. Kleine Änderungen reicht er direkt ein. `APUS_PIPELINE=0` deaktiviert den Thread, `APUS_PIPELINE=1` erzwingt ihn für jedes Bild. Schlägt die Erstellung fehl, erfolgt automatisch die direkte Einreichung.

Pro Fenster wartet höchstens ein Bild auf die Aufrufe für Einreichung und Präsentation. Vor dem Schreiben der nächsten GPU-Puffer, einer Neukonfiguration der Swapchain oder dem Schließen des Fensters wird die letzte Einreichung abgeholt. Normales Zeichnen wartet nicht auf GPU-Leerlauf.

## Wiederverwendung von GPU-Uploadpuffern

Standardmäßig reserviert `APUS_UPLOAD=ring` pro Renderer bei Bedarf 3 Zwischenplätze mit je höchstens 2 MiB. Raster, verstreute Änderungen, Glyphenaufträge und Konturen teilen den Platz des Bildes. Erst nach abgeschlossenem GPU-Lesen und erfolgreuter Neuzuordnung wird er erneut verwendet. Bei belegten Plätzen oder Platzmangel läuft der Upload direkt über die Warteschlange. Auch GPU-Zielpuffer und Bindungsgruppen für Glyphenaufträge und Konturen werden wiederverwendet. Der Konturspeicher wächst bei Bedarf.

`APUS_UPLOAD=reuse` verwendet nur Glyphenzielpuffer und Bindungsgruppen erneut. `APUS_UPLOAD=legacy` stellt den ursprünglichen Uploadweg wieder her. Alle drei Modi funktionieren mit `APUS_PIPELINE`. Bei `APUS_STATS=1` enthält `staged_bytes` auch die Füllbytes für die Ausrichtung im Zwischenspeicher.

## Verlaufspuffer

Jedes Terminal hält standardmäßig 10.000 Zeilen. Beim Scrollen werden Zeilenindizes üblicherweise in Blöcken von 1.000 reserviert und Zellen nach Bedarf zugewiesen. Ein gemeinsamer Hintergrundthread startet bei Bedarf und bereitet Leerzeilen vor. Jeder Lesethread nutzt eine eigene Ringwarteschlange mit einem Erzeuger und einem Verbraucher. Ziel sind 96 KiB bei 2 bis 48 Zeilen. Beim fortlaufenden Scrollen folgt der Nachschub dem Verbrauch. Nach dem Leerlaufen und Wiederauffüllen prüft der Thread weitere 32 Mikrosekunden auf Bedarf, um Wartezeiten bei Ausgabespitzen zu verkürzen. Bleibt die Warteschlange etwa 4 ms voll, pausiert er bis zur nächsten Entnahme. Fehlt eine vorbereitete Zeile, legt der aktuelle Thread sie an. Bei vollem Verlauf werden Zeilen zyklisch wiederverwendet.

## Benchmarks

### Messwerte für Apus und kitty

| Test | Apus | kitty |
| --- | ---: | ---: |
| Start bis zur ersten Inhaltseinreichung des Hauptfensters | 72.70 ms | 136.74 ms |
| XWayland-Tastendruck bis zum Hintergrundfarbwechsel (P50 / P95) | 0.78 / 1.05 ms | 0.75 / 1.12 ms |
| Leerzeilen, PTY-Rundlauf pro gescrollter Zeile | 17.3 µs | 711.8 µs |
| Kurztext, PTY-Rundlauf pro gescrollter Zeile | 17.3 µs | 1,106.9 µs |
| 50.000 Leerzeilen bei vollem Verlauf auf einmal scrollen | 1.31 ms | 15.53 ms |
| 50.000 Kurztextzeilen bei vollem Verlauf auf einmal scrollen | 4.71 ms | 15.99 ms |
| PSS des Terminalprozesses (vor Kurztext / nach 10.000 Zeilen) | 26.1 / 49.9 MiB | 70.9 / 102.5 MiB |

| PTY-Durchsatz (MiB/s, höher ist besser) | Apus | kitty |
| --- | ---: | ---: |
| ASCII | 278.3 | 232.8 |
| Chinesische und englische Protokolle | 211.3 | 139.1 |
| CSI-Steuersequenzen | 148.7 | 83.2 |
| Fortlaufendes Chinesisch mit automatischem Umbruch | 228.6 | 146.4 |
| Sprachmischung | 217.8 | 142.3 |
| Zusammengesetzte Emojis | 139.7 | 102.3 |

[Testumgebung, Methode und Befehle zur Wiederholung](../benchmarks.md)

## Überprüfung

```sh
cargo test --locked
# Einschließlich Vulkan-Rücklesen und interaktiver Shell-Bearbeitung. Erfordert chinesische und lateinische Schriften, Noto Color Emoji, Bash, Zsh und fish 4.x
cargo test --locked -- --include-ignored
cargo clippy --locked --all-targets --all-features -- -D warnings
```

## Text, Eingabe und Wiederherstellung

- Standardzellen messen 10×22 physische Pixel. Kombinierte Zeichen werden nach NFC normalisiert. Rustybuzz positioniert verbleibende Zusatzzeichen innerhalb der Zelle. Fettdruck bevorzugt die von Fontconfig ermittelte fette Variante und verwendet ersatzweise die normale.
- `vendor/alacritty_terminal` basiert auf 0.26.0. Das Terminal speichert weitere Codepunkte eines Emojis beim Schreiben in der ersten Zelle und erhält beim Kopieren die Originalsequenz. Übliche Familien, Berufe, Hauttöne, Flaggen, Tastensymbole und rote Herzen mit VS16 belegen jeweils zwei Spalten. Beispielsweise belegt `A👨‍👩‍👧‍👦B` vier. Behalte diese Änderung bei Aktualisierungen der Abhängigkeit bei und wiederhole die Tests.
- Für Bash, Zsh und fish legt Apus temporäre Sitzungsskripte an und lädt sie über `PROMPT_COMMAND`, `ZDOTDIR` und `XDG_DATA_DIRS`, ohne die Benutzerkonfiguration zu ändern. Rücktaste und Entf löschen standardmäßig ganze Emojis, auch mit den üblichen autopair-Belegungen von fish. Bei Nicht-ASCII-Text rufen Bash und Zsh über eine Pipe die aktuelle Apus-Datei zur Berechnung der Graphemgrenzen auf. Zsh aktiviert `COMBINING_CHARS`. Bash schaltet für die Standard-Rücktaste die Readline-Option `bind-tty-special-chars` ab, um ein Zurücksetzen bei jeder Eingabeaufforderung zu vermeiden. Auch die Hervorhebung des aktiven Bereichs (`enable-active-region`) wird deaktiviert, damit wandernde Markierungen beim schnellen Einfügen keine kurzzeitigen Verschiebungen erzeugen. Geklammertes Einfügen bleibt aktiv.
- Auf dem normalen Bildschirm erkennt Apus beim Wechsel in den geklammerten Einfügemodus die Shell anhand der Vordergrundprozessgruppe und passt die Cursorposition ihrer Breitenberechnung an. Beim Bearbeiten bleiben logische Zeilen erhalten. Anzeige und Kopieren ordnen umgebrochene Sequenzen nach verfügbarer Breite neu an und halten den Cursor hinter dem kombinierten Zeichen. Auch verschachteltes fish lädt die Löschbelegungen. Eigene Tasten, überschriebene Startvariablen, ausgelassene Skripte oder eine geleerte Umgebung können die Integration stören. Der Alternativbildschirm behält sein Cursorverhalten.
- Übliche xterm-Modifikatorsequenzen für F1–F12, Pfeiltasten, Pos1, Ende, Einfg, Entf und Bildtasten werden unterstützt. Apus-Kürzel haben Vorrang.
- Bei unerwartetem Geräteverlust oder Verlust der Renderfläche versucht das Fenster, GPU-Ressourcen neu aufzubauen. PTY, Kindprozesse und Verlauf bleiben erhalten. Nach fehlgeschlagener Initialisierung folgt ein verzögerter Neuversuch.

## Aktuelle Einschränkungen

- Pro Zelle werden höchstens die ersten 32 zusätzlichen Codepunkte dargestellt. Jeder Prozess registriert 16384 unterschiedliche Kombinationen. Danach erscheint bei neuen Kombinationen nur der erste Codepunkt. Komplexe Schriftformung über Zellgrenzen fehlt. Emojis benötigen PNG-Bitmaps der Schrift und können monochrom erscheinen. Fehlen sie, dienen Konturen, Grundzeichen oder Ersatzsymbole als Rückfall. Shells und Textoberflächen mit eigener Breitenberechnung können beim Bearbeiten auseinanderlaufen. Überlange Befehle lassen sich nur für den vom Shell-Editor tatsächlich ausgegebenen Teil neu umbrechen. Im Verlauf bleibt die ursprüngliche Zeilenaufteilung erhalten.
- Jeder Renderer hält bis zu 8191 nicht leere Glyphen im Cache. Fett und normal zählen getrennt. Bei zu wenig Kapazität oder zu kleinem Konturpuffer des Geräts pro Durchgang erscheinen nicht zugewiesene Glyphen als leere Quadrate.
- Das Kitty-Tastaturprotokoll wird teilweise unterstützt. Der GPU-Neuaufbau wurde mit simulierten Verlustmeldungen geprüft. Echte Treiberresets stehen noch aus. Eingabemessungen beschränken sich auf X11 / XWayland und erfassen nicht die gesamte Zeit vom physischen Tastendruck bis zur Lichtabgabe.

## Veröffentlichung

GitHub Actions baut, testet und paketiert auf nativen x86_64- und ARM64-Runnern mit Ubuntu 26.04. Nach Pushes auf main, Pull Requests oder manuellen Läufen sind die Artefakte im Workflow verfügbar. Ein Tag passend zur Version in Cargo.toml wie `v0.2.1` löst erst nach Erfolg beider Architekturen ein GitHub Release aus.

Entwicklung und Tests verwenden stabiles Rust. Das separate Profil `dist` optimiert Apus, alacritty_terminal und vte auf Geschwindigkeit, andere Abhängigkeiten und die Standardbibliothek auf Größe. Es aktiviert vollständiges LTO, entfernt Symbole und Backtraces der Standardbibliothek und bricht bei panic sofort ab. Auf Build-Systemen mit glibc 2.36 oder neuer komprimiert das Paketskript relative Relokationen mit RELR. Diese Pakete erfordern einen kompatiblen dynamischen Lader. Nutze zur Absturzdiagnose einen normalen Entwicklungsbuild.

Lokales Paketieren erfordert Python 3.11+ und nFPM 2.49.2. Die folgenden Befehle schreiben Pakete für die aktuelle Architektur nach `dist/`.

```sh
rustup toolchain install nightly-2026-12-26 --profile minimal --component rust-src
packaging/build.sh
```

## Lizenz

Apus steht ausschließlich unter der [GNU General Public License Version 3](../../LICENSE) (`GPL-3.0-only`). Drittanbieterkomponenten in `vendor/` behalten ihre eigenen Lizenzen.
