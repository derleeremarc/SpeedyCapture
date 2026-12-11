# SpeedyCapture

Schnelle Bildschirmaufnahmen mit Editor für Windows – geschrieben in Rust (egui + Win32/GDI), im Stil von
SpeedyPDF mit türkiser Akzentfarbe. Deutsch und Englisch (Katzen-Menü → Sprache: „Wie Windows“ = Standard –
Deutsch bei deutschem Windows, sonst Englisch –, oder fest Deutsch / English).

## Bedienung

| Taste | Aktion |
|---|---|
| **Druck** | Screenshot: Bereich aufziehen oder Fenster anklicken |
| **Umschalt+Druck** | Scrolling-Screenshot |
| **Alt+Druck** | Video aufnehmen (nochmals drücken = Stopp) |

Alle Kürzel sind in den Einstellungen änderbar (⚙ → „Ändern“, dann die gewünschte Taste drücken).

SpeedyCapture läuft im Hintergrund mit Tray-Symbol (Rechtsklick: Screenshot, Scrolling-Screenshot, Editor
öffnen, Verlaufsordner, Mit Windows starten, Einstellungen, Beenden; Linksklick: Editor). Das Schließen des
Editorfensters beendet das Programm nicht.

### Aufnahme

- Der Bildschirm wird eingefroren und abgedunkelt; das Fenster unter der Maus wird hervorgehoben –
  **ein Klick übernimmt das ganze Fenster** (magnetisch), Strg wählt stattdessen den Fensterteil
  (z. B. nur den Inhaltsbereich eines Browsers).
- Beim Aufziehen rasten die Kanten an Fenster- und Bildschirmkanten ein (Alt: ohne Einrasten).
- Danach lässt sich der Bereich an **acht Griffen anpassen** oder verschieben (auch per Pfeiltasten,
  Umschalt+Pfeil ändert die Größe, Strg+A = alle Bildschirme).
- Knopfleiste: **Bearbeiten** (Editor), **Kopieren**, **Speichern**, ✕. Enter = Standardaktion,
  Strg+C / Strg+S, Doppelklick = übernehmen, Esc oder Rechtsklick = abbrechen.

### Scrolling-Screenshot

Bereich wählen (standardmäßig rastet die Auswahl auf den scrollbaren Inhaltsbereich ein), „Scrollen starten“ –
dann selbst scrollen (Mausrad, Touchpad oder Tastatur), in beliebigem Tempo. SpeedyCapture fotografiert laufend
mit und setzt jedes neue Stück unten an. Feststehende Kopf- und Fußzeilen werden erkannt und nur einmal
übernommen, feste Seitenleisten neben dem Inhalt stören nicht. Fertig mit **Mausklick** (irgendwo), **Enter**
oder „Fertig“; **Esc**/✕ bricht ab. Der Abschlussklick geht nicht an die gescrollte Seite. Wurde zu weit auf
einmal gescrollt, meldet das Bedienfeld es – kurz zurückscrollen, dann geht es weiter.

### Video

Bereich wählen wie beim Screenshot, „Aufnahme starten“ – nach einem Countdown (Standard 3 Sekunden,
einstellbar 0–10) wird der Bereich samt Mauszeiger mit 30 Bildern/s als MP4 (H.264, Windows Media Foundation)
aufgenommen. Stopp über das Bedienfeld oder nochmals Alt+Druck; ✕ verwirft die Aufnahme. Enter/Esc werden
während der Aufnahme nicht abgefangen, damit man im aufgenommenen Programm normal arbeiten kann. Das Video
landet in `Videos\SpeedyCapture` (einstellbar) und als Datei in der Zwischenablage – direkt in Chats oder
Mails einfügbar; ein Klick auf den Hinweis öffnet den Ordner. Ton wird nicht aufgenommen.

### Editor

- Werkzeuge: Auswählen (V), **Markieren** (M, Textmarker), **Stift** (P), **Textbox** (T), **Hinweis** (H, gefüllte
  Textbox mit Pfeil – an der Zielstelle drücken und zur Box ziehen; Spitze am Griff verschiebbar), **Pfeil** (A),
  **Box eckig** (R, optional abgerundet), **Box rund** (E), **Überdecken** (D), **Weichzeichnen** (B)
- Farben, Strichstärke, Schriftgröße; Umschalt beim Zeichnen: gerade Linie / 15°-Pfeil / Quadrat / Kreis
- **Zuschneiden** (C): Rahmen an 8 Griffen anpassen oder neu aufziehen, Enter/Doppelklick übernimmt, Esc setzt zurück
- **Bild einfügen** (Strg+V) in den offenen Screenshot: Ecken ändern die Größe (Umschalt: frei), Kantenmitten
  schneiden das Bild zu (wieder aufziehbar). Ragt ein eingefügtes Bild über den Rand hinaus, wird die Bildfläche
  mit weißem Rand passend vergrößert (zum Kombinieren mehrerer Screenshots) und schrumpft wieder, wenn es
  zurückwandert. Strg+Umschalt+V öffnet die Zwischenablage als neuen Screenshot
- **Einbacken** (Schloss-Knopf, Strg+B; Menü: „Alle Anmerkungen einbacken“): fest ins Bild übernehmen, damit
  nichts mehr versehentlich verschoben wird – Rückgängig geht weiterhin
- Anmerkungen bleiben bearbeitbar: anklicken, verschieben, an den Griffen ändern, Entf löscht – auch ohne
  zum Auswählen-Werkzeug zu wechseln: mit einem Zeichenwerkzeug packt man Linien, Pfeile und Striche überall,
  Boxen und Flächen am Rand (innen wird weiter neu gezeichnet)
- Rückgängig/Wiederholen (Strg+Z / Strg+Y), Zoom (Strg+Mausrad, Strg+0 einpassen, Strg+1 = 100 %)
- **Kopieren** (Strg+C) als Bild in die Zwischenablage, **Speichern** (Strg+S) als PNG/JPG/BMP/WebP
- Unten die **letzten Screenshots** (Rechtsklick: Kopieren, Speichern unter, Im Ordner zeigen, Löschen)
- Bild öffnen (Strg+O), Drag & Drop, Bild aus der Zwischenablage einfügen (Strg+V)

### Einstellungen

Tastenkürzel, Druck-Taste vom Windows-Snipping-Tool lösen, nach der Aufnahme kopieren / Editor öffnen /
automatisch speichern (Ordner, PNG/JPG), mit Windows starten, Einrasten an Fenstern, Größe des Verlaufs.

Beim ersten Start übernimmt SpeedyCapture die Druck-Taste (Windows-Einstellung „Druck-Taste zum Öffnen des
Bildschirmausschnitts verwenden“ wird ausgeschaltet; der Deinstaller stellt den Windows-Standard wieder her).

## macOS und Linux

Gleiche Bedienung und gleicher Editor; Scrolling-Screenshot und Video folgen später.

| | macOS (ab 14) | Linux |
|---|---|---|
| Kürzel | **⇧⌘2** und **F13** (= Druck-Taste einer PC-Tastatur) | **Druck** |
| Hintergrund | Symbol in der Menüleiste | Tray-Symbol (GNOME: mit Erweiterung „AppIndicator“) |
| Bildschirm | ScreenCaptureKit – braucht einmalig die Berechtigung „Bildschirm- & Systemaudioaufnahme“ | X11 direkt, Wayland über das Desktop-Portal |
| Autostart | LaunchAgent `~/Library/LaunchAgents/ch.sabineundmarc.speedycapture.plist` | `~/.config/autostart/ch.sabineundmarc.speedycapture.desktop` |

GNOME: Das Kürzel wird als eigene Tastenkombination in den GNOME-Einstellungen eingetragen (sie startet
`speedycapture --capture`), GNOMEs Bildschirmfoto-Kürzel auf derselben Taste wird freigegeben. Die
ursprüngliche Belegung liegt in `~/.config/speedycapture/gnome-tasten.json`; in den Einstellungen
(„Druck-Taste öffnet das GNOME-Bildschirmfoto“) lässt sie sich zurückholen. Andere Desktops: SpeedyCapture
meldet das Kürzel unter X11 direkt an und weist darauf hin, falls ein anderes Programm die Taste belegt.

Aufbau: ein Hintergrundprozess (Menüleiste/Tray, Kürzel, Linux-Zwischenablage), das Auswahl-Overlay
(`--capture`) und der Editor (`--editor`) sind eigene Prozesse und reden über Unix-Sockets im
Laufzeitordner miteinander (`src/desk/`). Das Schliessen des Editors beendet nur den Editor.

Bauen:

```bash
./build-mac.sh --dev       # macOS, unsigniert zum Ausprobieren (signiert + notarisiert: ohne --dev)
./build-linux.sh          # Linux: dist/SpeedyCapture-<version>-x86_64.AppImage und dist/speedycapture_<version>_amd64.deb
```

Normalerweise bauen die GitHub-Actions-Workflows „macOS-DMG“ und „Linux-Pakete“ (Actions → Run workflow);
Signier-Secrets wie bei SpeedyPDF (`MACOS_CERT_P12`, `MACOS_CERT_PASSWORD`, `ASC_KEY_ID`, `ASC_ISSUER_ID`, `ASC_KEY_P8`).

Daten: macOS `~/Library/Application Support/SpeedyCapture` (Einstellungen und Verlauf),
Linux `~/.config/speedycapture` und `~/.local/share/speedycapture/Verlauf`.

## Daten

- Einstellungen: `%APPDATA%\SpeedyCapture\settings.json`
- Verlauf: `%LOCALAPPDATA%\SpeedyCapture\Verlauf` (`<id>.png` Original, `<id>.json` Anmerkungen,
  `<id>.thumb.png` Vorschau)

## Bauen

Voraussetzungen: Rust (MSVC), Visual Studio Build Tools (C++), Inno Setup 6.

```powershell
.\build-installer.ps1        # Tests + Release + dist\SpeedyCapture-Setup-<version>.exe
                             # + Kopie nach website\public\download (Version, Grösse, SHA-256 auf der Website)
cargo run                    # Entwicklung
cargo run -- --background    # wie beim Autostart: nur Tray
cargo test                   # Tests für das Zusammensetzen der Scrolling-Screenshots
```

Kommandozeile: `--capture`, `--scroll`, `--video`, `--settings`, `--background`; läuft SpeedyCapture schon, wird der
Befehl an die laufende Instanz weitergegeben.

Icon neu erzeugen (aus `assets/speedycapture.svg`): `cd tools/mkicon; cargo run --release`

## Aufbau

| Datei | Inhalt |
|---|---|
| `src/main.rs` | Start, Einzelinstanz, Kommandozeile |
| `src/hook.rs` | globaler Tastatur-Hook (eigener Thread) |
| `src/tray.rs` | Tray-Symbol, Menü, Aufnahmeabläufe |
| `src/overlay.rs` | Auswahl-Overlay (Win32/GDI): Einrasten, Griffe, Knopfleiste |
| `src/scroll.rs`, `src/stitch.rs` | Scrolling-Aufnahme und Zusammensetzen |
| `src/video.rs` | Videoaufnahme (Countdown, Media-Foundation-Encoder, Bedienfeld) |
| `src/capture.rs` | Bildschirm abgreifen, Fenster- und Monitorliste |
| `src/render.rs` | Anmerkungen einbrennen (tiny-skia, ab_glyph) |
| `src/app.rs`, `src/app/ui.rs` | Editor (egui) |
| `src/history.rs` | Verlauf der letzten Screenshots |
| `src/images.rs` | Eingefügte Bilder (`img-<schlüssel>.png` im Verlauf) |

Hinweis: winit meldet die Tastatur für „Raw Input“ an; solange das Editorfenster den Fokus hat, ruft Windows
dann keine globalen Tastatur-Hooks auf. `winsys::drop_raw_keyboard()` meldet sie deshalb wieder ab.
