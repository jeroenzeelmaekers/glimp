//! What AppKit says things look like: the system colours for each appearance, and the symbols
//! the menu bar item's menu gets.

use block2::RcBlock;
use objc2_app_kit::{
    NSAppearance, NSAppearanceNameAccessibilityHighContrastAqua, NSAppearanceNameAccessibilityHighContrastDarkAqua,
    NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSColor, NSColorSpace,
};

/// AppKit's dynamic system colours, resolved for one appearance, as straight sRGB `[r, g, b, a]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SystemColors {
    pub window_background: [f32; 4],
    pub under_page_background: [f32; 4],
    pub control_background: [f32; 4],
    pub label: [f32; 4],
    pub secondary_label: [f32; 4],
    pub tertiary_label: [f32; 4],
    pub separator: [f32; 4],
    pub fill: [f32; 4],
    pub secondary_fill: [f32; 4],
    pub tertiary_fill: [f32; 4],
    pub quaternary_fill: [f32; 4],
    pub red: [f32; 4],
}

fn srgb(color: &NSColor) -> [f32; 4] {
    color.colorUsingColorSpace(&NSColorSpace::sRGBColorSpace()).map_or([0.0, 0.0, 0.0, 1.0], |c| {
        [c.redComponent() as f32, c.greenComponent() as f32, c.blueComponent() as f32, c.alphaComponent() as f32]
    })
}

/// Reads the system colours as they are in the light or dark appearance. HIG › Color: "Avoid
/// hard-coding system color values"; these follow the release, the accessibility settings and
/// Increase Contrast. Cheap enough, but callers should cache the result.
/// The system colours as `dark` (or light) resolves them, and with `high_contrast` the
/// Increase Contrast variants (HIG › Accessibility: the accessibility appearances).
pub fn system_colors(dark: bool, high_contrast: bool) -> SystemColors {
    // SAFETY: the appearance names are valid static strings.
    let name = unsafe {
        match (dark, high_contrast) {
            (false, false) => NSAppearanceNameAqua,
            (true, false) => NSAppearanceNameDarkAqua,
            (false, true) => NSAppearanceNameAccessibilityHighContrastAqua,
            (true, true) => NSAppearanceNameAccessibilityHighContrastDarkAqua,
        }
    };
    let read = || SystemColors {
        window_background: srgb(&NSColor::windowBackgroundColor()),
        under_page_background: srgb(&NSColor::underPageBackgroundColor()),
        control_background: srgb(&NSColor::controlBackgroundColor()),
        label: srgb(&NSColor::labelColor()),
        secondary_label: srgb(&NSColor::secondaryLabelColor()),
        tertiary_label: srgb(&NSColor::tertiaryLabelColor()),
        separator: srgb(&NSColor::separatorColor()),
        fill: srgb(&NSColor::systemFillColor()),
        secondary_fill: srgb(&NSColor::secondarySystemFillColor()),
        tertiary_fill: srgb(&NSColor::tertiarySystemFillColor()),
        quaternary_fill: srgb(&NSColor::quaternarySystemFillColor()),
        red: srgb(&NSColor::systemRedColor()),
    };
    let Some(appearance) = NSAppearance::appearanceNamed(name) else { return read() };
    let out = std::cell::Cell::new(None);
    let block = block2::StackBlock::new(|| out.set(Some(read())));
    appearance.performAsCurrentDrawingAppearance(&block);
    out.take().unwrap_or_else(read)
}

/// Whether menus put a symbol beside their items: macOS 26 and later (HIG › Menus). Earlier
/// releases show text only, and an app's own menu shouldn't be the odd one out.
pub fn menus_show_symbols() -> bool {
    let at_least = objc2_foundation::NSOperatingSystemVersion { majorVersion: 26, minorVersion: 0, patchVersion: 0 };
    objc2_foundation::NSProcessInfo::processInfo().isOperatingSystemAtLeastVersion(at_least)
}

/// Gives the menu bar item's menu SF Symbols, as AppKit gives the standard menu items theirs on
/// macOS 26 and later. Rune builds that menu as a real `NSMenu` but has no item images, so this
/// watches `NSMenuDidAddItemNotification` (posted synchronously as each item is added, before
/// the menu is shown) and sets the symbol `symbol_for` names for the item's title. Only items
/// whose action is Rune's tray menu action are touched, so other menus are left alone. Does
/// nothing before macOS 26. Call once, on the main thread.
pub fn decorate_tray_menus(symbol_for: fn(&str) -> Option<&'static str>) {
    use objc2::sel;
    use objc2_app_kit::{NSImage, NSMenu, NSMenuDidAddItemNotification};
    use objc2_foundation::{NSNotification, NSNotificationCenter, NSString};
    use std::ptr::NonNull;

    static ONCE: std::sync::Once = std::sync::Once::new();
    if !menus_show_symbols() {
        return;
    }
    ONCE.call_once(|| {
        let block = RcBlock::new(move |note: NonNull<NSNotification>| {
            if objc2::MainThreadMarker::new().is_none() {
                return;
            }
            // SAFETY: AppKit passes a live notification for the duration of the call.
            let note = unsafe { note.as_ref() };
            let Some(menu) = note.object().and_then(|o| o.downcast::<NSMenu>().ok()) else { return };
            for i in 0..menu.numberOfItems() {
                let Some(item) = menu.itemAtIndex(i) else { continue };
                if item.action() != Some(sel!(runeTrayMenuPick:)) || item.image().is_some() {
                    continue;
                }
                let Some(name) = symbol_for(&item.title().to_string()) else { continue };
                // The title names the item, so the symbol needs no description of its own.
                if let Some(image) = NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str(name), None) {
                    item.setImage(Some(&image));
                }
            }
        });
        // SAFETY: a valid notification name, any sender, delivered synchronously on the
        // posting thread; the observer lives for the rest of the process.
        let observer = unsafe {
            NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
                Some(NSMenuDidAddItemNotification),
                None,
                None,
                &block,
            )
        };
        std::mem::forget(observer);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_colours_resolve_per_appearance() {
        let (light, dark) = (system_colors(false, false), system_colors(true, false));
        let luma = |c: [f32; 4]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        assert!(luma(light.window_background) > 0.7, "light windows are light: {:?}", light.window_background);
        assert!(luma(dark.window_background) < 0.3, "dark windows are dark: {:?}", dark.window_background);
        assert!(luma(light.label) < 0.2 && luma(dark.label) > 0.8, "labels contrast with them");
        assert!(light.secondary_label[3] < light.label[3], "secondary labels are quieter");
        assert!(light.red[0] > 0.8 && light.red[1] < 0.4, "system red is red: {:?}", light.red);
        if std::env::var_os("GLIMP_PRINT_COLORS").is_some() {
            println!("light {light:#?}\ndark {dark:#?}");
        }
    }
}
