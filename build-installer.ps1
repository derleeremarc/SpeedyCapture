# Baut SpeedyCapture (Release) und den Windows-Installer nach dist\
# Fehler von cargo/ISCC werden über $LASTEXITCODE geprüft (PowerShell 5.1 hält
# Statusausgaben auf stderr sonst für Fehler)
$ErrorActionPreference = "Continue"
Set-Location $PSScriptRoot
$env:Path += ";$env:USERPROFILE\.cargo\bin"

$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
Write-Host "SpeedyCapture $version - Tests ..."
cargo test --release
if ($LASTEXITCODE -ne 0) { throw "Tests fehlgeschlagen" }
Write-Host "Release-Build ..."
cargo build --release
if ($LASTEXITCODE -ne 0) { throw "cargo build fehlgeschlagen" }

$iscc = @(
    "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe",
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
    "$env:ProgramFiles\Inno Setup 6\ISCC.exe"
) | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { throw "Inno Setup 6 nicht gefunden (winget install JRSoftware.InnoSetup)" }

& $iscc "/DAppVersion=$version" installer\SpeedyCapture.iss
if ($LASTEXITCODE -ne 0) { throw "Installer-Build fehlgeschlagen" }
Write-Host "Fertig: dist\SpeedyCapture-Setup-$version.exe"
