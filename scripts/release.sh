#!/bin/bash
# Builds a release of Glimp for Homebrew: dist/Glimp-<version>.zip and dist/glimp.rb, the cask
# that installs it from the GitHub release.
#
#   scripts/release.sh                       # the version in Cargo.toml
#
# Signing and notarization, when the credentials are there:
#   GLIMP_SIGN_IDENTITY="Developer ID Application: …"   # from `security find-identity -p codesigning`
#   GLIMP_NOTARY_PROFILE=glimp                          # from `xcrun notarytool store-credentials glimp`
# Without them the app is signed ad hoc, and macOS will refuse to open the downloaded copy
# until it is notarized (see the README).
set -euo pipefail
cd "$(dirname "$0")/.."

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
ZIP="dist/Glimp-$VERSION.zip"
mkdir -p dist
rm -f "$ZIP"

./scripts/bundle.sh
APP="target/Glimp.app"

if [ -n "${GLIMP_SIGN_IDENTITY:-}" ] && [ -n "${GLIMP_NOTARY_PROFILE:-}" ]; then
    echo "Notarizing…"
    ditto -c -k --sequesterRsrc --keepParent "$APP" "dist/notarize.zip"
    xcrun notarytool submit "dist/notarize.zip" --keychain-profile "$GLIMP_NOTARY_PROFILE" --wait
    xcrun stapler staple "$APP"
    rm -f "dist/notarize.zip"
    NOTARIZED=yes
else
    NOTARIZED=no
fi

ditto -c -k --sequesterRsrc --keepParent "$APP" "$ZIP"
SHA="$(shasum -a 256 "$ZIP" | cut -d' ' -f1)"
sed -e "s/@VERSION@/$VERSION/" -e "s/@SHA256@/$SHA/" packaging/glimp.rb.in > dist/glimp.rb

echo
echo "Glimp $VERSION  (notarized: $NOTARIZED)"
echo "  $ZIP"
echo "  sha256 $SHA"
echo "  dist/glimp.rb"
echo
echo "To publish:"
echo "  gh release create v$VERSION $ZIP --title \"Glimp $VERSION\" --notes \"…\""
echo "  cp dist/glimp.rb <homebrew-tap>/Casks/glimp.rb  # then commit and push the tap"
