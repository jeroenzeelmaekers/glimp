#!/bin/bash
# Builds target/Glimp.app: a release binary wrapped as a menu bar (no Dock icon) application.
#
# macOS ties the Screen Recording permission to the app's code signature. This script signs
# ad hoc by default, with a requirement on the bundle identifier so the permission carries over
# from one build to the next.
# Set GLIMP_SIGN_IDENTITY to a signing identity ("Apple Development: …" or "Developer ID
# Application: …") to keep the permission across rebuilds; with a Developer ID the app is
# signed with the hardened runtime and a secure timestamp, as notarization requires.
set -euo pipefail
cd "$(dirname "$0")/.."

cargo build --release

APP="target/Glimp.app"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/release/glimp "$APP/Contents/MacOS/glimp"
[ -f assets/AppIcon.icns ] || ./scripts/make-icon.sh

# The app icon. macOS 26 and later draw the layered Icon Composer icon (assets/AppIcon.icon)
# from the asset catalog, with its dark, clear and tinted appearances; compiling it needs
# Xcode's actool, which the Command Line Tools don't include. Without it, or on macOS 14 and
# 15, the bitmap AppIcon.icns is used, which macOS 26 and later re-mask to their own shape.
ICON_NAME=""
if ACTOOL="$(xcrun --find actool 2>/dev/null)" && "$ACTOOL" --version >/dev/null 2>&1; then
    PARTIAL="$(mktemp -d)"
    "$ACTOOL" assets/AppIcon.icon --compile "$APP/Contents/Resources" \
        --platform macosx --target-device mac --minimum-deployment-target 14.0 \
        --app-icon AppIcon --output-partial-info-plist "$PARTIAL/partial.plist" \
        --errors --warnings --output-format human-readable-text
    rm -rf "$PARTIAL"
    if [ -f "$APP/Contents/Resources/Assets.car" ]; then
        ICON_NAME="<key>CFBundleIconName</key><string>AppIcon</string>"
        echo "Compiled assets/AppIcon.icon into Assets.car"
    fi
else
    echo "No actool (Xcode isn't installed): using the bitmap AppIcon.icns only"
fi
# actool also writes an AppIcon.icns rendered from the .icon for older macOS; keep it if so.
[ -f "$APP/Contents/Resources/AppIcon.icns" ] || cp assets/AppIcon.icns "$APP/Contents/Resources/AppIcon.icns"

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>Glimp</string>
    <key>CFBundleDisplayName</key><string>Glimp</string>
    <key>CFBundleIdentifier</key><string>io.github.jeroenzeelmaekers.glimp</string>
    <key>CFBundleIconFile</key><string>AppIcon</string>
    ${ICON_NAME}
    <key>CFBundleExecutable</key><string>glimp</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>${VERSION}</string>
    <key>CFBundleVersion</key><string>${VERSION}</string>
    <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
    <key>LSMinimumSystemVersion</key><string>14.0</string>
    <key>LSArchitecturePriority</key><array><string>arm64</string></array>
    <key>NSHumanReadableCopyright</key><string>© 2026 Jeroen Zeelmaekers</string>
    <key>LSUIElement</key><true/>
    <!-- The system allocator keeps freed blocks of megabytes ready for reuse, still counted
         against the app: a capture's pixels stay in its footprint long after they are let go
         (90 MB rather than 40 after a few full-display captures). Glimp sits in the menu bar
         far longer than it captures, so it gives them straight back. -->
    <key>LSEnvironment</key><dict><key>MallocLargeCache</key><string>0</string></dict>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
    <key>LSApplicationCategoryType</key><string>public.app-category.utilities</string>
    <key>CFBundleDocumentTypes</key>
    <array>
        <dict>
            <key>CFBundleTypeName</key><string>Image</string>
            <key>CFBundleTypeRole</key><string>Editor</string>
            <key>LSHandlerRank</key><string>Alternate</string>
            <key>LSItemContentTypes</key><array><string>public.image</string></array>
        </dict>
    </array>
</dict>
</plist>
PLIST

if [ -n "${GLIMP_SIGN_IDENTITY:-}" ]; then
    codesign --force --options runtime --timestamp --sign "$GLIMP_SIGN_IDENTITY" "$APP"
else
    # Ad hoc, with a designated requirement naming the bundle identifier rather than this
    # build's exact hash, so Screen Recording access granted to one build carries over to the
    # next. A real signing identity replaces this.
    codesign --force --sign - -r='designated => identifier "io.github.jeroenzeelmaekers.glimp"' "$APP"
fi
echo "Built $APP ($(du -sh "$APP" | cut -f1))"
echo "Run it with: open $APP"
