#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
ZIP="dist/Glimp-$VERSION.zip"
mkdir -p dist
rm -f "$ZIP"

./scripts/bundle.sh --universal
APP="target/Glimp.app"
lipo "$APP/Contents/MacOS/glimp" -verify_arch arm64 x86_64

NOTARY_AUTH=()
if [ -n "${GLIMP_NOTARY_PROFILE:-}" ]; then
    NOTARY_AUTH=(--keychain-profile "$GLIMP_NOTARY_PROFILE")
elif [ -n "${GLIMP_NOTARY_KEY:-}" ]; then
    NOTARY_AUTH=(--key "$GLIMP_NOTARY_KEY" --key-id "$GLIMP_NOTARY_KEY_ID" --issuer "$GLIMP_NOTARY_ISSUER")
fi

if [ -n "${GLIMP_SIGN_IDENTITY:-}" ] && [ ${#NOTARY_AUTH[@]} -gt 0 ]; then
    echo "Notarizing…"
    ditto -c -k --sequesterRsrc --keepParent "$APP" "dist/notarize.zip"
    xcrun notarytool submit "dist/notarize.zip" "${NOTARY_AUTH[@]}" --wait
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
