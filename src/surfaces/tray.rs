//! The menu bar item: the app's home, as it has no Dock icon.

use std::sync::Mutex;

use rune::{Tray, TrayEvent, TrayIcon, TrayItem, TraySpec};

use crate::capture::Mode;
use crate::hub;
use crate::platform;
use crate::prefs::Prefs;

/// The menu bar glyph: the app icon's viewfinder corners on an 18-point grid at 1× and 2×,
/// drawn by `examples/make-icon.rs`. A template image (black and clear), so macOS tints it for
/// light and dark menu bars, and for the highlight while its menu is open (HIG › The menu bar).
fn glyph() -> TrayIcon {
    let one = TrayIcon::from_png(include_bytes!("../../assets/MenuBarIcon.png"));
    let two = TrayIcon::from_png(include_bytes!("../../assets/MenuBarIcon@2x.png"));
    match (one, two) {
        (Ok(one), Ok(two)) => one.with_representation(two).point_size(18.0, 18.0).template(true),
        // The PNGs are built into the binary and checked by a test; this can't happen.
        _ => TrayIcon::rgba(18, 18, vec![0; 18 * 18 * 4]).template(true),
    }
}

/// Each menu item's id, title and SF Symbol. The titles follow HIG › Menus: title case, no
/// articles, and an ellipsis where the command asks for more before it acts. macOS 26 and later
/// show a symbol beside each item: one per item, never repeated, and every item of a group has
/// one. Settings and Quit use the symbols AppKit gives the standard Settings and Quit items.
const ITEMS: [(&str, &str, &str); 7] = [
    ("area", "Capture Area", "plus.viewfinder"),
    ("region", "Capture Region", "rectangle.dashed"),
    ("window", "Capture Window", "macwindow"),
    ("fullscreen", "Capture Fullscreen", "display"),
    ("scrolling", "Capture Scrolling", "arrow.up.and.down.square"),
    ("settings", "Settings…", "gear"),
    ("quit", "Quit Glimp", "xmark.interface.window"),
];

/// The SF Symbol for a menu item's title.
fn symbol(title: &str) -> Option<&'static str> {
    ITEMS.iter().find(|(_, label, _)| *label == title).map(|(_, _, symbol)| *symbol)
}

/// The menu item `id`, showing `shortcut` as its key equivalent when it parses.
fn item(id: &str, shortcut: &str) -> TrayItem {
    let label = ITEMS.iter().find(|(key, _, _)| *key == id).map_or(id, |(_, label, _)| *label);
    let item = TrayItem::action(id, label);
    match shortcut.parse::<rune::Shortcut>() {
        Ok(parsed) if !shortcut.is_empty() => item.key_equivalent(parsed),
        _ => item,
    }
}

/// The menu: a real `NSMenu` (HIG › The menu bar: a menu, not a popover), grouped as macOS
/// menus are, with the captures first, then Settings, then Quit.
fn menu(prefs: &Prefs) -> Vec<TrayItem> {
    vec![
        item("area", &prefs.shortcut_area),
        item("region", &prefs.shortcut_region),
        item("window", &prefs.shortcut_window),
        item("fullscreen", &prefs.shortcut_fullscreen),
        item("scrolling", &prefs.shortcut_scrolling),
        TrayItem::Separator,
        item("settings", "cmd+,"),
        TrayItem::Separator,
        item("quit", "cmd+q"),
    ]
}

/// The menu bar item, kept so its menu can follow changed shortcuts.
static TRAY: Mutex<Option<Tray>> = Mutex::new(None);

/// Rebuilds the menu, so it shows the current shortcuts.
pub fn refresh(prefs: &Prefs) {
    if let Some(tray) = TRAY.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        tray.set_menu(menu(prefs));
    }
}

/// Adds the menu bar item. It lives for the rest of the process.
pub fn install(prefs: &Prefs) {
    // Before the item exists, so its menu gets its symbols from the first time it's built.
    platform::appearance::decorate_tray_menus(symbol);
    let spec = TraySpec::new("io.github.jeroenzeelmaekers.glimp", "Glimp", glyph()).tooltip("Glimp").menu(menu(prefs)).menu_on_primary_click(true);
    match Tray::new(spec, |event| {
        if let TrayEvent::Menu(id) = event {
            match id.as_str() {
                "area" => hub::start(Mode::Area),
                "window" => hub::start(Mode::Window),
                "fullscreen" => hub::start(Mode::Fullscreen),
                "region" => hub::start(Mode::Region),
                "scrolling" => hub::start(Mode::Scrolling),
                "settings" => hub::open_settings(),
                "quit" => hub::quit(),
                _ => {}
            }
        }
    }) {
        Ok(tray) => *TRAY.lock().unwrap_or_else(|e| e.into_inner()) = Some(tray),
        Err(err) => eprintln!("glimp: no menu bar item: {err}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_bar_icon_loads_at_both_scales() {
        assert!(rune::TrayIcon::from_png(include_bytes!("../../assets/MenuBarIcon.png")).is_ok());
        assert!(rune::TrayIcon::from_png(include_bytes!("../../assets/MenuBarIcon@2x.png")).is_ok());
    }

    #[test]
    fn every_menu_item_has_its_own_system_symbol() {
        let mut seen = std::collections::HashSet::new();
        for (id, label, name) in ITEMS {
            assert!(seen.insert(name), "{name} is used twice");
            assert_eq!(symbol(label), Some(name));
            assert_eq!(item(id, ""), TrayItem::action(id, label));
            let image = objc2_app_kit::NSImage::imageWithSystemSymbolName_accessibilityDescription(
                &objc2_foundation::NSString::from_str(name),
                None,
            );
            assert!(image.is_some(), "{name} is an SF Symbol on this macOS");
        }
    }

    #[test]
    fn settings_and_quit_have_their_standard_key_equivalents() {
        let items = menu(&Prefs::default());
        let shortcut = |id: &str| {
            items.iter().find_map(|i| match i {
                TrayItem::KeyEquivalent { item, shortcut, .. } if matches!(&**item, TrayItem::Action { id: x, .. } if x == id) => {
                    Some(shortcut.clone())
                }
                _ => None,
            })
        };
        assert_eq!(shortcut("settings"), "cmd+,".parse().ok());
        assert_eq!(shortcut("quit"), "cmd+q".parse().ok());
    }
}
