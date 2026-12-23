#!/usr/bin/env bash
# Build NUCLEON.app and a DMG from a release binary.
#   packaging/macos/bundle.sh <binary> <version> <output-dir> [VARIANT]
# The binary must already be a thin or universal Mach-O executable.
set -euo pipefail

BIN="$1"
VERSION="$2"
OUT_DIR="$3"
VARIANT="${4:-macos-universal}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"

APP="$OUT_DIR/NUCLEON.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/nucleon"
chmod +x "$APP/Contents/MacOS/nucleon"
sed "s/__VERSION__/$VERSION/g" "$ROOT/packaging/macos/Info.plist" > "$APP/Contents/Info.plist"
cp "$ROOT/assets/icon.icns" "$APP/Contents/Resources/icon.icns"
printf 'APPL????' > "$APP/Contents/PkgInfo"

# Ad-hoc signature: enough to launch on Apple silicon without a developer ID.
codesign --force --deep --sign - "$APP" >/dev/null 2>&1 || true

STAGE="$OUT_DIR/dmg-stage"
rm -rf "$STAGE"
mkdir -p "$STAGE"
cp -R "$APP" "$STAGE/NUCLEON.app"
ln -s /Applications "$STAGE/Applications"

DMG="$OUT_DIR/NUCLEON-$VERSION-$VARIANT.dmg"
rm -f "$DMG"
hdiutil create -volname "NUCLEON $VERSION" -srcfolder "$STAGE" -ov -format UDZO "$DMG" >/dev/null
rm -rf "$STAGE"
echo "built $APP and $DMG"
