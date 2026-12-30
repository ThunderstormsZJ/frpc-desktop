#!/usr/bin/env bash
# Builds the fnOS native package (.fpk) from the already-built fnos-server
# binary and the fnOS web frontend (dist-fnos).
#
# Usage: scripts/build-fnos-fpk.sh [server-binary]
# Environment:
#   FNPACK       path to the fnpack binary (default: fnpack from PATH)
#   SERVER_BIN   server binary path (default: src-tauri/target/release/fnos-server)
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

FNPACK="${FNPACK:-fnpack}"
SERVER_BIN="${1:-${SERVER_BIN:-$ROOT/src-tauri/target/release/fnos-server}}"
UI_DIR="$ROOT/dist-fnos"
PACK_DIR="$ROOT/fnos"
APP_SERVER_DIR="$PACK_DIR/app/server"

if [ ! -f "$SERVER_BIN" ]; then
  echo "error: fnos-server binary not found: $SERVER_BIN" >&2
  exit 1
fi
if [ ! -f "$UI_DIR/index.html" ]; then
  echo "error: fnOS frontend not built: $UI_DIR/index.html (run npm run build:fnos)" >&2
  exit 1
fi

VERSION="$(node -p "require('./package.json').version")"
sed -i "s/^version=.*/version=${VERSION}/" "$PACK_DIR/manifest"

rm -rf "$APP_SERVER_DIR"
mkdir -p "$APP_SERVER_DIR"
cp "$SERVER_BIN" "$APP_SERVER_DIR/fnos-server"
chmod +x "$APP_SERVER_DIR/fnos-server"
cp -R "$UI_DIR" "$APP_SERVER_DIR/ui"

if ! command -v "$FNPACK" >/dev/null 2>&1 && [ ! -x "$FNPACK" ]; then
  echo "error: fnpack not found: $FNPACK" >&2
  exit 1
fi

"$FNPACK" build --nosign --directory "$PACK_DIR"

OUT="$ROOT/Frpc-Desktop_${VERSION}_fnos_x86.fpk"
if [ -f "$ROOT/frpc-desktop.fpk" ]; then
  mv -f "$ROOT/frpc-desktop.fpk" "$OUT"
elif [ -f "$PACK_DIR/frpc-desktop.fpk" ]; then
  mv -f "$PACK_DIR/frpc-desktop.fpk" "$OUT"
fi
if [ ! -f "$OUT" ]; then
  echo "error: expected package was not created at $OUT" >&2
  exit 1
fi
ls -l "$OUT"
