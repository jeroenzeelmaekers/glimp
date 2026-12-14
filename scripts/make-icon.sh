#!/bin/bash
# Draws the app icon (examples/make-icon.rs):
#   - assets/AppIcon.icns (+ AppIcon.png): the bitmap icon, on the legacy macOS grid. macOS 14
#     and 15 show it as drawn; macOS 26 and later re-mask it to their own shape and add the
#     Liquid Glass edge, and use it whenever the app has no compiled Icon Composer icon.
#   - assets/AppIcon.icon/Assets/mark.svg: the one vector layer of the Icon Composer icon,
#     assets/AppIcon.icon. Its icon.json (background gradient, glass, dark appearance) is kept
#     by hand or edited in Icon Composer; this script doesn't touch it.
#   - assets/MenuBarIcon.png and MenuBarIcon@2x.png: the menu bar template image.
#
# The Icon Composer icon is what macOS 26 and later want (HIG › App icons): layered, unmasked,
# with Default, Dark, Clear and Tinted appearances the system builds from the layers. Compiling
# it needs Xcode (actool), not just the Command Line Tools:
#   1. Install Xcode 26 or later, then `sudo xcode-select -s /Applications/Xcode.app`.
#      `xcrun actool --version` should now print a version.
#   2. Optional: open assets/AppIcon.icon in Icon Composer (Xcode › Open Developer Tool) to
#      check each appearance and tune the glass; it saves back into the same folder.
#   3. Run scripts/bundle.sh. It compiles the icon into Contents/Resources/Assets.car and sets
#      CFBundleIconName; without actool it ships AppIcon.icns alone, as before.
set -euo pipefail
cd "$(dirname "$0")/.."
SET="$(mktemp -d)/AppIcon.iconset"
cargo run --quiet --example make-icon -- "$SET" assets
iconutil -c icns "$SET" -o assets/AppIcon.icns
cp "$SET/icon_512x512@2x.png" assets/AppIcon.png
rm -rf "$(dirname "$SET")"
echo "Wrote assets/AppIcon.icns, AppIcon.png, AppIcon.icon/Assets/mark.svg and MenuBarIcon{,@2x}.png"
