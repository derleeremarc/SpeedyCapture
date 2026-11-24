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
SpeedyCapture scrollt per Mausrad automatisch weiter und setzt die Bilder zusammen. Feststehende Kopf- und
Fußzeilen werden erkannt und nur einmal übernommen. Am Ende hört es von selbst auf; vorher mit **Enter/Fertig**
beenden oder mit **Esc** abbrechen. Maus aus dem Bereich bewegen = pausieren.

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
