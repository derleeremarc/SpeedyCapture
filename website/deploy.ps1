# Lädt die SpeedyCapture-Website auf den Server (Windows-eigenes OpenSSH: scp/ssh).
#   .\deploy.ps1 -Server root@80.47.224.123
#   .\deploy.ps1 -Server root@80.47.224.123 -Key C:\Users\Marc\.ssh\server_key
#   .\deploy.ps1 -Server meinserver        (Host-Eintrag aus ~/.ssh/config)
# Beim ersten Mal wird zusätzlich der Container gestartet; danach genügt das Hochladen,
# nginx liefert die neuen Dateien sofort aus. Alte Installer im Download-Ordner des
# Servers werden entfernt (es bleibt nur, was lokal in public\download liegt).
param(
    [Parameter(Mandatory = $true)][string]$Server,
    [string]$Pfad = "/opt/speedycapture",
    [string]$Key                                     # optional: SSH-Schlüsseldatei, falls nicht Standard
)
# Fehler werden über $LASTEXITCODE geprüft: Windows PowerShell 5.1 hält sonst jede
# Ausgabe auf stderr (z. B. "Container ... Running" von docker compose) für einen Fehler.
$ErrorActionPreference = "Continue"
$hier = $PSScriptRoot
$opt = @()
if ($Key) { $opt = @("-i", $Key) }

function Pruefen($was) {
    if ($LASTEXITCODE -ne 0) { throw "$was fehlgeschlagen (Exit-Code $LASTEXITCODE)" }
}

ssh @opt $Server "mkdir -p $Pfad"
Pruefen "Ordner anlegen"
scp @opt "$hier\server\docker-compose.yml" "$hier\server\nginx-docker.conf" "${Server}:$Pfad/"
Pruefen "Server-Konfiguration hochladen"
scp @opt -r "$hier\public" "${Server}:$Pfad/"
Pruefen "Website hochladen"

# Alte Installer entfernen: alles ausser den lokal vorhandenen Setup-Dateien
$aktuell = @(Get-ChildItem "$hier\public\download" -Filter "SpeedyCapture-Setup-*.exe" -ErrorAction SilentlyContinue | ForEach-Object { $_.Name })
if ($aktuell.Count -gt 0) {
    $behalten = ($aktuell | ForEach-Object { "! -name '$_'" }) -join " "
    ssh @opt $Server "find $Pfad/public/download -maxdepth 1 -type f -name 'SpeedyCapture-Setup-*.exe' $behalten -print -delete"
    Pruefen "Alte Installer entfernen"
}

# scp übernimmt von Windows aus Ordnerrechte 707 (für alle beschreibbar) – auf 755 korrigieren
ssh @opt $Server "find $Pfad/public -type d -exec chmod 755 {} +"
Pruefen "Ordnerrechte setzen"

ssh @opt $Server "cd $Pfad && docker compose up -d 2>&1 && docker ps --filter name=speedycapture-web"
Pruefen "Container starten"
Write-Host "Fertig: https://speedycapture.sabineundmarc.ch"
