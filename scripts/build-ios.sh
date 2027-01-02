#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
IOS_DIR="$ROOT_DIR/apps/aether-ios"
export PATH="$HOME/.cargo/bin:$PATH"

VERSION="$(sed -n 's/^version = "\([^"]*\)".*/\1/p' "$ROOT_DIR/Cargo.toml" | head -n 1)"
VERSION="${VERSION:-0.2.1}"
BUILD_NUM="$(date +%Y%m%d%H)"
MIN_IOS="16.0"

SDK_PATH="$(xcrun --sdk iphoneos --show-sdk-path)"
OUT_DIR="$ROOT_DIR/target/aarch64-apple-ios/release/bundle"
OBJ_DIR="$OUT_DIR/obj"
STAGE_DIR="$OUT_DIR/Payload"
APP_BUNDLE="$STAGE_DIR/Aether.app"
IPA_PATH="$OUT_DIR/Aether_${VERSION}_unsigned.ipa"

echo "==> Building Aether iOS v${VERSION} (unsigned IPA, minOS ${MIN_IOS})..."

echo "==> [1/5] Building Rust staticlib (aether-ios-ffi, aarch64-apple-ios)..."
export IPHONEOS_DEPLOYMENT_TARGET="$MIN_IOS"
cargo build --release -p aether-ios-ffi --target aarch64-apple-ios
RUST_LIB="$ROOT_DIR/target/aarch64-apple-ios/release/libaether_ios_ffi.a"

echo "==> [2/5] Compiling ObjC++ native media engine (VideoToolbox / Metal / AudioToolbox)..."
rm -rf "$OBJ_DIR" "$STAGE_DIR" "$IPA_PATH"
mkdir -p "$OBJ_DIR" "$APP_BUNDLE"

OBJ_FILES=()
for src in "$IOS_DIR"/Native/*.mm; do
  base="$(basename "$src" .mm)"
  obj="$OBJ_DIR/${base}.o"
  xcrun -sdk iphoneos clang++ -std=c++17 -fobjc-arc -O2 \
    -arch arm64 -isysroot "$SDK_PATH" -miphoneos-version-min="$MIN_IOS" \
    -I"$IOS_DIR/Native" -I"$ROOT_DIR/crates/aether-ios-ffi/include" \
    -c "$src" -o "$obj"
  OBJ_FILES+=("$obj")
done

echo "==> [3/5] Compiling SwiftUI app and linking Aether arm64 binary..."
SWIFT_FILES=()
while IFS= read -r f; do
  SWIFT_FILES+=("$f")
done < <(find "$IOS_DIR/Sources" -name '*.swift' | sort)

xcrun -sdk iphoneos swiftc \
  -O -whole-module-optimization \
  -target "arm64-apple-ios${MIN_IOS}" \
  -sdk "$SDK_PATH" \
  -parse-as-library \
  -import-objc-header "$IOS_DIR/Native/AetherIosBridgingHeader.h" \
  -I "$IOS_DIR/Native" \
  -I "$ROOT_DIR/crates/aether-ios-ffi/include" \
  "${SWIFT_FILES[@]}" \
  "${OBJ_FILES[@]}" \
  "$RUST_LIB" \
  -lc++ \
  -framework SwiftUI \
  -framework UIKit \
  -framework Foundation \
  -framework Metal \
  -framework QuartzCore \
  -framework VideoToolbox \
  -framework CoreMedia \
  -framework CoreVideo \
  -framework AudioToolbox \
  -framework AVFoundation \
  -framework GameController \
  -framework CoreHaptics \
  -framework CoreGraphics \
  -framework Security \
  -o "$APP_BUNDLE/Aether"

echo "==> [4/5] Compiling Assets.xcassets (AppIcon + LaunchBg) & Info.plist..."
ASSETS_TMP="$OBJ_DIR/Assets.xcassets"
ICONSET_TMP="$OBJ_DIR/icon.iconset"
mkdir -p "$ASSETS_TMP/AppIcon.appiconset" "$ASSETS_TMP/LaunchBg.colorset"

cat > "$ASSETS_TMP/Contents.json" <<'EOF'
{ "info": { "author": "xcode", "version": 1 } }
EOF

cat > "$ASSETS_TMP/LaunchBg.colorset/Contents.json" <<'EOF'
{
  "colors": [
    {
      "color": {
        "color-space": "srgb",
        "components": { "alpha": "1.000", "blue": "0.098", "green": "0.071", "red": "0.063" }
      },
      "idiom": "universal"
    }
  ],
  "info": { "author": "xcode", "version": 1 }
}
EOF

iconutil -c iconset "$ROOT_DIR/apps/aether-windows/src-tauri/icons/icon.icns" -o "$ICONSET_TMP"
SRC_ICON="$ICONSET_TMP/icon_512x512@2x.png"
if [[ ! -f "$SRC_ICON" ]]; then
  SRC_ICON="$ICONSET_TMP/icon_512x512.png"
fi
cp "$SRC_ICON" "$ASSETS_TMP/AppIcon.appiconset/AppIcon-1024.png"

cat > "$ASSETS_TMP/AppIcon.appiconset/Contents.json" <<'EOF'
{
  "images": [
    {
      "filename": "AppIcon-1024.png",
      "idiom": "universal",
      "platform": "ios",
      "size": "1024x1024"
    }
  ],
  "info": { "author": "xcode", "version": 1 }
}
EOF

xcrun actool "$ASSETS_TMP" \
  --compile "$APP_BUNDLE" \
  --platform iphoneos \
  --minimum-deployment-target "$MIN_IOS" \
  --app-icon AppIcon \
  --output-partial-info-plist "$OBJ_DIR/assetcatalog_info.plist" >/dev/null

sed -e "s/__AETHER_VERSION__/${VERSION}/g" -e "s/__AETHER_BUILD__/${BUILD_NUM}/g" \
  "$IOS_DIR/Resources/Info.plist" > "$APP_BUNDLE/Info.plist"

# Merge actool CFBundleIcons into Info.plist if present
/usr/libexec/PlistBuddy -c "Merge $OBJ_DIR/assetcatalog_info.plist" "$APP_BUNDLE/Info.plist" >/dev/null 2>&1 || true
plutil -convert binary1 "$APP_BUNDLE/Info.plist"

echo "==> [5/5] Packaging unsigned IPA..."
(cd "$OUT_DIR" && zip -qr "$IPA_PATH" Payload)

echo ""
echo "Done!"
echo "  App: $APP_BUNDLE"
echo "  IPA: $IPA_PATH ($(du -h "$IPA_PATH" | awk '{print $1}'))"
