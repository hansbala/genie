#!/usr/bin/env bash
# Build Genie.app (and a zip of it) the same way for local testing and for releases.
#
#   scripts/bundle.sh                 # release build, ad-hoc signed: target/bundle/Genie.app
#   scripts/bundle.sh --no-build      # bundle an existing target/release/genie (CI's sign job)
#   GENIE_SIGN_IDENTITY="Developer ID Application: Name (TEAMID)" scripts/bundle.sh
#
# With a real identity the bundle gets the hardened runtime and a secure timestamp, which
# notarization requires. Ad-hoc bundles run locally but macOS treats each build as a new app.
set -euo pipefail

cd "$(dirname "$0")/.."
ROOT=$PWD
OUT=${GENIE_BUNDLE_DIR:-$ROOT/target/bundle}
IDENTITY=${GENIE_SIGN_IDENTITY:--}
BUILD=1

for arg in "$@"; do
  case $arg in
    --no-build) BUILD=0 ;;
    *) echo "unknown argument: $arg" >&2; exit 2 ;;
  esac
done

VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
BUILD_NUMBER=${GENIE_BUILD_NUMBER:-$(git rev-list --count HEAD 2>/dev/null || echo 1)}
ARCH=$(uname -m)
BIN=$ROOT/target/release/genie

if [[ $BUILD == 1 ]]; then
  cargo build --release --locked -p genie
fi
[[ -x $BIN ]] || { echo "missing $BIN" >&2; exit 1; }

APP=$OUT/Genie.app
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/genie"
cp assets/AppIcon.icns "$APP/Contents/Resources/AppIcon.icns"
cp THIRD_PARTY_NOTICES.md LICENSE "$APP/Contents/Resources/" 2>/dev/null || true
sed -e "s/@VERSION@/$VERSION/" -e "s/@BUILD@/$BUILD_NUMBER/" packaging/Info.plist > "$APP/Contents/Info.plist"
plutil -lint -s "$APP/Contents/Info.plist"

if [[ $IDENTITY == "-" ]]; then
  codesign --force --sign - --entitlements packaging/Genie.entitlements "$APP"
else
  codesign --force --sign "$IDENTITY" --options runtime --timestamp \
    --entitlements packaging/Genie.entitlements "$APP"
fi
codesign --verify --strict --verbose=2 "$APP"

ZIP=$OUT/Genie-$VERSION-$ARCH.zip
rm -f "$ZIP"
# ditto keeps the bundle's symlinks, permissions and signature intact (zip -r does not).
ditto -c -k --keepParent "$APP" "$ZIP"

echo "app: $APP"
echo "zip: $ZIP ($(du -h "$ZIP" | cut -f1))"
