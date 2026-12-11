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

# Website: neuesten Installer nach public\download legen und Download-Angaben nachführen
$web = Join-Path $PSScriptRoot "website\public"
if (Test-Path $web) {
    $setup = Join-Path $PSScriptRoot "dist\SpeedyCapture-Setup-$version.exe"
    $dl = Join-Path $web "download"
    New-Item -ItemType Directory -Force $dl | Out-Null
    Get-ChildItem $dl -Filter "SpeedyCapture-Setup-*.exe" | Remove-Item -Force
    Copy-Item $setup $dl
    $hash = (Get-FileHash $setup -Algorithm SHA256).Hash.ToLower()
    $mb = [math]::Round((Get-Item $setup).Length / 1MB, 1)
    $mbDe = $mb.ToString("0.0", [Globalization.CultureInfo]::InvariantCulture).Replace(".", ",")
    $mbEn = $mb.ToString("0.0", [Globalization.CultureInfo]::InvariantCulture)
    $utf8 = New-Object System.Text.UTF8Encoding($false)
    foreach ($seite in @(@{ Datei = "index.html"; Groesse = "Gr$([char]0xF6)sse"; MB = $mbDe }, @{ Datei = "en\index.html"; Groesse = "Size"; MB = $mbEn })) {
        $f = Join-Path $web $seite.Datei
        if (-not (Test-Path $f)) { continue }
        $html = [IO.File]::ReadAllText($f, $utf8)
        $html = [regex]::Replace($html, 'SpeedyCapture-Setup-[0-9.]+\.exe', "SpeedyCapture-Setup-$version.exe")
        # nur die erste Angabe (Windows-Karte); Mac/Linux haben eigene Versionen und Groessen
        $html = ([regex]'(<li><span>Version</span><span>)[^<]*(</span></li>)').Replace($html, "`${1}$version`${2}", 1)
        $html = ([regex]"(<li><span>$($seite.Groesse)</span><span>)[^<]*(</span></li>)").Replace($html, "`${1}$($seite.MB) MB`${2}", 1)
        $html = [regex]::Replace($html, '(<details class="hash">.*?<code>Get-FileHash</code>.*?<code>)[0-9a-f]{64}(</code>)', "`${1}$hash`${2}", 'Singleline')
        [IO.File]::WriteAllText($f, $html, $utf8)
    }
    Write-Host "Website: download\SpeedyCapture-Setup-$version.exe ($mbEn MB, SHA-256 $hash)"
}
