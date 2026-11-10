# SpeedyCapture – Website

Statische Website (Deutsch/Englisch) für https://speedycapture.sabineundmarc.ch – gleiches Gerüst wie die
SpeedyPDF-Website, mit der türkisen Akzentfarbe von SpeedyCapture. Alles, was ausgeliefert wird, liegt in `public/`.

```
public/
  index.html              Startseite Deutsch (englischsprachige Browser werden beim Erstbesuch auf /en/ geleitet)
  en/index.html           Startseite Englisch
  datenschutz/            Datenschutz & Disclaimer (DE)
  en/privacy/             Privacy & Disclaimer (EN)
  download/               Windows-Installer
  img/ assets/            Screenshots (WebP), Logo, Speedy-Foto, CSS, JS, Material-Icons-Schrift
screenshots/windows/de|en Original-Screenshots (PNG) – Quelle für public/img/windows
server/                   docker-compose.yml, nginx-docker.conf, speedycapture.caddy
deploy.ps1                Hochladen und Container starten
```

## Erstmals auf den Server bringen

Gleicher Server und gleicher Caddy wie bei SpeedyPDF. DNS `speedycapture.sabineundmarc.ch -> 80.47.224.123` muss gesetzt sein.

1. Auf dem Windows-PC, im Ordner `website`:
   ```powershell
   .\deploy.ps1 -Server <dein-ssh-ziel>
   ```
   Kopiert alles nach `/opt/speedycapture` und startet den Container `speedycapture-web`.

2. Auf dem Server:
   ```bash
   cat > /opt/proxy/sites/speedycapture.caddy <<'X'
   speedycapture.sabineundmarc.ch {
       encode gzip
       reverse_proxy speedycapture-web:80
   }
   X
   docker exec proxy-caddy-1 caddy validate --config /etc/caddy/Caddyfile
   docker exec -w /etc/caddy proxy-caddy-1 caddy reload
   ```

Spätere Änderungen: einfach `deploy.ps1` erneut ausführen. Es entfernt dabei auf dem Server alte Installer, die
lokal nicht mehr in `public/download` liegen.

## Screenshots

Screenshots (am besten 2400×1560 oder ein anderes Format 20:13)
als PNG ablegen unter:

| Deutsch (`screenshots/windows/de/`) | Englisch (`screenshots/windows/en/`) |
|---|---|
| `1-aufnahme.png` – Auswahl-Overlay mit Knopfleiste | `1-capture.png` |
| `2-editor.png` – Editor mit Pfeilen, Boxen, Text | `2-editor.png` |
| `3-scrolling.png` – Scrolling-Screenshot | `3-scrolling.png` |
| `4-einstellungen.png` – Einstellungen | `4-settings.png` |
| `5-menue.png` – Menü | `5-menu.png` |

Umwandeln nach `public/img/windows/...` als WebP, 1600 px breit (z. B. ImageMagick:
`magick 1-editor.png -resize 1600x -quality 82 ..\..\..\public\img\windows\de\2-editor.webp`).

## Neue Version

1. Version in `Cargo.toml` erhöhen und `build-installer.ps1` (im Projektordner) ausführen. Das Skript legt die neue
   `SpeedyCapture-Setup-x.y.z.exe` automatisch nach `public/download/` (alte wird gelöscht) und passt in
   `index.html` und `en/index.html` Dateiname, Version, Grösse und SHA-256 an.
2. Kontrollieren und mit `deploy.ps1` hochladen.
3. Bei Änderungen an CSS/JS die Zahl in `style.css?v=…` / `site.js?v=…` in allen HTML-Dateien erhöhen.

## Kontaktangaben

Stehen in `public/datenschutz/index.html` und `public/en/privacy/index.html` unter «Verantwortlich» / «Responsible».
Sobald ein Postfach da ist, dort die Postadresse ergänzen (auch auf der SpeedyPDF-Website).
