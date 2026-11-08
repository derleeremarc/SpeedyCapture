# Lädt die SpeedyCapture-Website auf den Server (Windows-eigenes OpenSSH: scp/ssh).
#   .\deploy.ps1 -Server root@80.47.224.123
#   .\deploy.ps1 -Server root@80.47.224.123 -Key C:\Users\Marc\.ssh\server_key
#   .\deploy.ps1 -Server meinserver        (Host-Eintrag aus ~/.ssh/config)
# Beim ersten Mal wird zusätzlich der Container gestartet; danach genügt das Hochladen,
# nginx liefert die neuen Dateien sofort aus.
param(
    [Parameter(Mandatory = $true)][string]$Server,
    [string]$Pfad = "/opt/speedycapture",
    [string]$Key                                     # optional: SSH-Schlüsseldatei, falls nicht Standard
)
$ErrorActionPreference = "Stop"
$hier = $PSScriptRoot
$opt = @()
if ($Key) { $opt = @("-i", $Key) }

ssh @opt $Server "mkdir -p $Pfad"
scp @opt "$hier\server\docker-compose.yml" "$hier\server\nginx-docker.conf" "${Server}:$Pfad/"
scp @opt -r "$hier\public" "${Server}:$Pfad/"
ssh @opt $Server "cd $Pfad && docker compose up -d && docker ps --filter name=speedycapture-web"
Write-Host "Fertig: https://speedycapture.sabineundmarc.ch"
