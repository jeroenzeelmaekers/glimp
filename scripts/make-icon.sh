#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
SET="$(mktemp -d)/AppIcon.iconset"
cargo run --quiet --example make-icon -- "$SET" assets
iconutil -c icns "$SET" -o assets/AppIcon.icns
cp "$SET/icon_512x512@2x.png" assets/AppIcon.png
rm -rf "$(dirname "$SET")"
echo "Wrote assets/AppIcon.icns, AppIcon.png, AppIcon.icon/Assets/mark.svg and MenuBarIcon{,@2x}.png"
