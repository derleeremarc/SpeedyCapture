#!/bin/bash
# SpeedyCapture für Linux (x86_64) bauen: AppImage und .deb in dist/.
# Läuft normalerweise in GitHub Actions (.github/workflows/linux.yml), geht aber auf jedem
# Linux-Rechner mit Rust, curl und dpkg-deb. Ältere Basis (z. B. Ubuntu 22.04) = läuft auf mehr Systemen.
#
#   ./build-linux.sh
set -euo pipefail
cd "$(dirname "$0")"

VERSION=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
APPID=ch.sabineundmarc.speedycapture
OUT=target/linux
mkdir -p dist "$OUT"

# --- Programm
cargo build --release --bin SpeedyCapture

# --- gemeinsamer Inhalt: Programm, Menüeintrag, Symbole, Lizenzen
stage() {
    local root=$1
    install -Dm755 target/release/SpeedyCapture "$root/usr/bin/speedycapture"
    install -Dm644 "linux/$APPID.desktop" "$root/usr/share/applications/$APPID.desktop"
    for s in 32 48 64 128 256 512; do
        install -Dm644 "assets/linux/speedycapture-$s.png" "$root/usr/share/icons/hicolor/${s}x${s}/apps/$APPID.png"
    done
    install -Dm644 assets/fonts/LiberationSans-LICENSE.txt "$root/usr/share/doc/speedycapture/LiberationSans-LICENSE.txt"
    install -Dm644 assets/fonts/MaterialIcons-LICENSE.txt "$root/usr/share/doc/speedycapture/MaterialIcons-LICENSE.txt"
}

# --- .deb (Debian, Ubuntu, Mint …)
DEB_ROOT="$OUT/deb"
rm -rf "$DEB_ROOT"
stage "$DEB_ROOT"
mkdir -p "$DEB_ROOT/DEBIAN"
SIZE_KB=$(du -sk "$DEB_ROOT/usr" | cut -f1)
cat > "$DEB_ROOT/DEBIAN/control" <<EOF
Package: speedycapture
Version: $VERSION
Architecture: amd64
Maintainer: SpeedyCapture <info@sabineundmarc.ch>
Installed-Size: $SIZE_KB
Depends: libc6 (>= 2.35), libgcc-s1, libgl1, libegl1, libxkbcommon0, libwayland-client0, libwayland-egl1, libx11-6, libxcursor1, libxrandr2, libxi6, libxkbcommon-x11-0
Recommends: xdg-desktop-portal, libglib2.0-bin, zenity | kdialog, fontconfig
Section: graphics
Priority: optional
Homepage: https://speedycapture.sabineundmarc.ch
Description: Fast screenshots with an editor
 Select an area, window or screen with one key, then add arrows, text,
 highlights and blur, copy or save. No account, no ads, no internet access.
 German and English.
EOF
DEB="dist/speedycapture_${VERSION}_amd64.deb"
dpkg-deb --root-owner-group --build "$DEB_ROOT" "$DEB" >/dev/null
echo "Fertig: $DEB"

# --- AppImage (läuft ohne Installation auf fast jeder Distribution)
APPDIR="$OUT/AppDir"
rm -rf "$APPDIR"
stage "$APPDIR"
cp "linux/$APPID.desktop" "$APPDIR/$APPID.desktop"
cp assets/linux/speedycapture-256.png "$APPDIR/$APPID.png"
ln -sf "$APPID.png" "$APPDIR/.DirIcon"
cat > "$APPDIR/AppRun" <<'EOF'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
exec "$HERE/usr/bin/speedycapture" "$@"
EOF
chmod 755 "$APPDIR/AppRun"
TOOL="$OUT/appimagetool"
if [ ! -x "$TOOL" ]; then
    curl -fsSL -o "$TOOL" "https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage"
    chmod 755 "$TOOL"
fi
APPIMAGE="dist/SpeedyCapture-$VERSION-x86_64.AppImage"
rm -f "$APPIMAGE"
ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 "$TOOL" --no-appstream "$APPDIR" "$APPIMAGE" >/dev/null
echo "Fertig: $APPIMAGE"

echo
for f in "$DEB" "$APPIMAGE"; do
    echo "$(basename "$f"): $(du -h "$f" | cut -f1), SHA-256 $(sha256sum "$f" | cut -d' ' -f1)"
done
