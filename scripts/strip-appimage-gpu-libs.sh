#!/usr/bin/env bash
set -euo pipefail

# Strip bundled Ubuntu 22.04 GPU/VA-API/Vulkan driver loaders from the AppImage so the
# host system's native libva/libvdpau/libvulkan loaders are used (enabling Intel Arc,
# modern AMD, and NVIDIA hardware decoding on Arch, Fedora, Ubuntu 24.04+, etc.).

APPIMAGE_DIR="src-tauri/target/release/bundle/appimage"
OUT_APPIMAGE="$(find "$APPIMAGE_DIR" -maxdepth 1 -type f -name '*.AppImage' | head -n 1)"
if [[ -z "$OUT_APPIMAGE" ]]; then
  echo "No .AppImage found in $APPIMAGE_DIR" >&2
  exit 1
fi

APPDIR="$(find "$APPIMAGE_DIR" -maxdepth 1 -type d -name '*.AppDir' | head -n 1 || true)"
CLEANUP_TMP=""
if [[ -z "$APPDIR" ]]; then
  CLEANUP_TMP="$(mktemp -d)"
  trap 'rm -rf "$CLEANUP_TMP"' EXIT
  (
    cd "$CLEANUP_TMP"
    chmod +x "$OLDPWD/$OUT_APPIMAGE"
    APPIMAGE_EXTRACT_AND_RUN=1 "$OLDPWD/$OUT_APPIMAGE" --appimage-extract >/dev/null
  )
  APPDIR="$CLEANUP_TMP/squashfs-root"
fi

echo "Stripping host GPU/VA-API loaders from $APPDIR/usr/lib..."
rm -fv \
  "$APPDIR"/usr/lib/libva.so* \
  "$APPDIR"/usr/lib/libva-drm.so* \
  "$APPDIR"/usr/lib/libva-wayland.so* \
  "$APPDIR"/usr/lib/libva-x11.so* \
  "$APPDIR"/usr/lib/libva-glx.so* \
  "$APPDIR"/usr/lib/libvdpau.so* \
  "$APPDIR"/usr/lib/libvulkan.so* \
  "$APPDIR"/usr/lib/libwayland-client.so* \
  "$APPDIR"/usr/lib/libwayland-egl.so* \
  "$APPDIR"/usr/lib/gstreamer-1.0/libgstva*.so* \
  "$APPDIR"/usr/lib/gstreamer-1.0/libgstmsdk*.so* || true

if [[ ! -f "$APPDIR/usr/lib/libmpv.so.1" && ! -f "$APPDIR/usr/lib/libmpv.so.2" ]]; then
  echo "ERROR: bundled libmpv missing from $APPDIR/usr/lib" >&2
  exit 1
fi

if ! find "$APPDIR/usr/lib" -maxdepth 3 -name 'libgst*.so' | grep -q .; then
  echo "WARNING: no bundled GStreamer plugins detected in $APPDIR/usr/lib" >&2
fi

APPIMAGETOOL="$(find "${HOME}/.cache/tauri" -maxdepth 2 -type f -name 'appimagetool*' 2>/dev/null | head -n 1 || true)"
if [[ -z "$APPIMAGETOOL" ]]; then
  APPIMAGETOOL="/tmp/appimagetool-x86_64.AppImage"
  curl -fsSL "https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage" -o "$APPIMAGETOOL"
fi
chmod +x "$APPIMAGETOOL"

CLEAN_NAME="$(basename "$OUT_APPIMAGE" | tr ' ' '.')"
FINAL_PATH="$APPIMAGE_DIR/$CLEAN_NAME"
rm -f "$OUT_APPIMAGE" "$FINAL_PATH"

ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 "$APPIMAGETOOL" --no-appstream "$APPDIR" "$FINAL_PATH"
chmod +x "$FINAL_PATH"
ls -lh "$FINAL_PATH"
