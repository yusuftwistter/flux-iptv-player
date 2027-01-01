#!/usr/bin/env bash
# Downloads the pinned CPU llama-server used by the lightweight local model.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TAG="b13887"
DEST="$ROOT/src-tauri/lib/llama"
URL="https://github.com/ggml-org/llama.cpp/releases/download/${TAG}/llama-${TAG}-bin-ubuntu-x64.tar.gz"

if [[ -x "$DEST/llama-server" ]]; then
  echo "llama-server already present in $DEST"
  exit 0
fi

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
curl -L --fail --retry 3 -o "$TMP/llama.tar.gz" "$URL"
tar -xzf "$TMP/llama.tar.gz" -C "$TMP"
SRC="$(find "$TMP" -type f -name llama-server | head -n 1)"
if [[ -z "$SRC" ]]; then
  echo "llama-server was not found in the downloaded archive." >&2
  exit 1
fi
SRC_DIR="$(dirname "$SRC")"
mkdir -p "$DEST"
cp -L "$SRC_DIR/llama-server" "$DEST/llama-server"
# Copy real files and also materialize soname aliases. Some disks cannot store symlinks.
while IFS= read -r lib; do
  base="$(basename "$lib")"
  cp -L "$lib" "$DEST/$base"
  case "$base" in
    *.so.*.*)
      soname="${base%.*}"
      cp -L "$lib" "$DEST/$soname"
      ;;
  esac
done < <(find "$SRC_DIR" -maxdepth 1 \( -name 'libllama*.so*' -o -name 'libggml*.so*' -o -name 'libmtmd*.so*' \))
chmod +x "$DEST/llama-server"
echo "Installed CPU llama-server into $DEST"
