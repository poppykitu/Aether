#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
APP_DIR="$ROOT_DIR/apps/aether-windows"
TAURI_DIR="$APP_DIR/src-tauri"
export PATH="$HOME/.cargo/bin:$PATH"

VERSION="$(sed -n 's/^version = "\([^"]*\)".*/\1/p' "$ROOT_DIR/Cargo.toml" | head -n 1)"
VERSION="${VERSION:-0.1.0}"
echo "==> Building Aether macOS v${VERSION}..."
echo "==> [1/4] Building aether-client (release)..."
cargo build --release -p aether-client

echo "==> [2/4] Building Aether Tauri app (.app)..."
npx --prefix "$APP_DIR" tauri build --bundles app --config "$TAURI_DIR/tauri.macos.conf.json"

BUNDLE_APP="$ROOT_DIR/target/release/bundle/macos/Aether.app"
CLIENT_BIN="$ROOT_DIR/target/release/aether-client"
if [[ ! -d "$BUNDLE_APP" ]]; then
  echo "ERROR: Expected app bundle not found at $BUNDLE_APP" >&2
  exit 1
fi

echo "==> [3/4] Embedding aether-client inside Aether.app/Contents/MacOS..."
cp "$CLIENT_BIN" "$BUNDLE_APP/Contents/MacOS/aether-client"
chmod +x "$BUNDLE_APP/Contents/MacOS/aether-client"
codesign --force --deep --sign - "$BUNDLE_APP"

echo "==> [4/4] Creating Aether.dmg..."
DMG_DIR="$ROOT_DIR/target/release/bundle/dmg"
mkdir -p "$DMG_DIR"
DMG_PATH="$DMG_DIR/Aether_${VERSION}_aarch64.dmg"
STAGE_DIR="$(mktemp -d)"
trap 'rm -rf "$STAGE_DIR"' EXIT
cp -R "$BUNDLE_APP" "$STAGE_DIR/Aether.app"
ln -s /Applications "$STAGE_DIR/Applications"
hdiutil create -volname "Aether" -srcfolder "$STAGE_DIR" -ov -format UDZO "$DMG_PATH"

echo ""
echo "Done!"
echo "  App: $BUNDLE_APP"
echo "  DMG: $DMG_PATH"
