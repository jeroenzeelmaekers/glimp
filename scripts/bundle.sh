#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."

APP="target/Glimp.app"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"

case "${1-}" in
    --universal)
        SLICES=()
        for target in aarch64-apple-darwin x86_64-apple-darwin; do
            cargo build --release --target "$target"
            SLICES+=("target/$target/release/glimp")
        done
        lipo -create -output "$APP/Contents/MacOS/glimp" "${SLICES[@]}"
        ;;
    "")
        cargo build --release
        cp target/release/glimp "$APP/Contents/MacOS/glimp"
        ;;
    *)
        echo "usage: scripts/bundle.sh [--universal]" >&2
        exit 2
        ;;
esac
[ -f assets/AppIcon.icns ] || ./scripts/make-icon.sh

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
    <key>LSArchitecturePriority</key><array><string>arm64</string><string>x86_64</string></array>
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
    <key>CFBundleURLTypes</key>
    <array>
        <dict>
            <key>CFBundleURLName</key><string>io.github.jeroenzeelmaekers.glimp</string>
            <key>CFBundleURLSchemes</key><array><string>glimp</string></array>
        </dict>
    </array>
    <key>CFBundleDocumentTypes</key>
    <array>
        <dict>
            <key>CFBundleTypeName</key><string>Image</string>
            <key>CFBundleTypeRole</key><string>Editor</string>
            <key>LSHandlerRank</key><string>Alternate</string>
            <key>LSItemContentTypes</key><array><string>public.image</string></array>
        </dict>
        <dict>
            <key>CFBundleTypeName</key><string>Glimp Project</string>
            <key>CFBundleTypeRole</key><string>Editor</string>
            <key>LSHandlerRank</key><string>Owner</string>
            <key>LSItemContentTypes</key><array><string>io.github.jeroenzeelmaekers.glimp.project</string></array>
        </dict>
    </array>
    <key>UTExportedTypeDeclarations</key>
    <array>
        <dict>
            <key>UTTypeIdentifier</key><string>io.github.jeroenzeelmaekers.glimp.project</string>
            <key>UTTypeDescription</key><string>Glimp Project</string>
            <key>UTTypeConformsTo</key><array><string>public.data</string></array>
            <key>UTTypeTagSpecification</key>
            <dict>
                <key>public.filename-extension</key><array><string>glimp</string></array>
            </dict>
        </dict>
    </array>
</dict>
</plist>
PLIST

if [ -n "${GLIMP_SIGN_IDENTITY:-}" ]; then
    codesign --force --options runtime --timestamp --sign "$GLIMP_SIGN_IDENTITY" "$APP"
else
    codesign --force --sign - -r='designated => identifier "io.github.jeroenzeelmaekers.glimp"' "$APP"
fi
echo "Built $APP ($(du -sh "$APP" | cut -f1))"
echo "Run it with: open $APP"
