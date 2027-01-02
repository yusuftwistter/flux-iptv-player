#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
VERSION="$(node -p "require('$ROOT/package.json').version")"
BIN=""
for candidate in \
  "$ROOT/src-tauri/target/release/fluxiptv" \
  "${CARGO_TARGET_DIR:-}/release/fluxiptv"
do
  if [[ -n "$candidate" && -x "$candidate" ]]; then
    BIN="$candidate"
    break
  fi
done

if [[ -z "$BIN" ]]; then
  echo "Release binary not found. Build the Linux app first." >&2
  exit 1
fi

WORKDIR="$(mktemp -d)"
trap 'rm -rf "$WORKDIR"' EXIT
# Keep the staged tree outside makepkg's pkgdir. makepkg uses $WORKDIR/pkg/$pkgname.
mkdir -p "$WORKDIR/stage/usr/bin" \
  "$WORKDIR/stage/usr/lib/flux-iptv-player/llama" \
  "$WORKDIR/stage/usr/share/applications" \
  "$WORKDIR/stage/usr/share/icons/hicolor/32x32/apps" \
  "$WORKDIR/stage/usr/share/icons/hicolor/128x128/apps" \
  "$WORKDIR/stage/usr/share/icons/hicolor/256x256/apps" \
  "$WORKDIR/stage/usr/share/pixmaps"

install -Dm755 "$BIN" "$WORKDIR/stage/usr/bin/flux-iptv-player"
if [[ -x "$ROOT/src-tauri/lib/llama/llama-server" ]]; then
  cp -a "$ROOT/src-tauri/lib/llama/." "$WORKDIR/stage/usr/lib/flux-iptv-player/llama/"
fi
install -Dm644 "$ROOT/src-tauri/icons/32x32.png" \
  "$WORKDIR/stage/usr/share/icons/hicolor/32x32/apps/flux-iptv-player.png"
install -Dm644 "$ROOT/src-tauri/icons/128x128.png" \
  "$WORKDIR/stage/usr/share/icons/hicolor/128x128/apps/flux-iptv-player.png"
install -Dm644 "$ROOT/src-tauri/icons/128x128@2x.png" \
  "$WORKDIR/stage/usr/share/icons/hicolor/256x256/apps/flux-iptv-player.png"
install -Dm644 "$ROOT/src-tauri/icons/128x128.png" \
  "$WORKDIR/stage/usr/share/pixmaps/flux-iptv-player.png"

cat > "$WORKDIR/stage/usr/share/applications/flux-iptv-player.desktop" <<EOF
[Desktop Entry]
Name=Flux IPTV Player
Comment=Windows and Linux desktop media player
Exec=flux-iptv-player
Icon=flux-iptv-player
Terminal=false
Type=Application
Categories=AudioVideo;Player;Video;
StartupWMClass=flux-iptv-player
EOF

cat > "$WORKDIR/PKGBUILD" <<EOF
pkgname=flux-iptv-player
pkgver=${VERSION}
pkgrel=1
pkgdesc="Flux IPTV Player desktop media player"
arch=('x86_64')
url="https://github.com/yusuftwistter/flux-iptv-player"
license=('GPL-3.0-only')
depends=('webkit2gtk-4.1' 'mpv' 'gst-plugins-base' 'gst-plugins-good' 'gst-plugins-bad' 'gst-libav' 'libayatana-appindicator' 'hicolor-icon-theme' 'gcc-libs')
options=('!strip')
package() {
  cp -a "$WORKDIR/stage/." "\$pkgdir/"
}
EOF

OUT="$ROOT/release"
mkdir -p "$OUT"
(
  cd "$WORKDIR"
  makepkg -f --noconfirm --nodeps
  cp -f ./*.pkg.tar.* "$OUT/"
)

ls -lh "$OUT"/flux-iptv-player-*.pkg.tar.*
