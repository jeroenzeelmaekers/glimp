use std::sync::Mutex;

use rune::{Tray, TrayEvent, TrayIcon, TrayItem, TraySpec};

use crate::capture::Mode;
use crate::hub;
use crate::platform;
use crate::prefs::Prefs;

fn glyph() -> TrayIcon {
    let one = TrayIcon::from_png(include_bytes!("../../assets/MenuBarIcon.png"));
    let two = TrayIcon::from_png(include_bytes!("../../assets/MenuBarIcon@2x.png"));
    match (one, two) {
        (Ok(one), Ok(two)) => one.with_representation(two).point_size(18.0, 18.0).template(true),
        _ => TrayIcon::rgba(18, 18, vec![0; 18 * 18 * 4]).template(true),
    }
}

const ITEMS: [(&str, &str, &str); 16] = [
    ("area", "Capture Area", "plus.viewfinder"),
    ("region", "Capture Region", "rectangle.dashed"),
    ("window", "Capture Window", "macwindow"),
    ("fullscreen", "Capture Fullscreen", "display"),
    ("scrolling", "Capture Scrolling", "arrow.up.and.down.square"),
    ("settings", "Settings…", "gear"),
    ("quit", "Quit Glimp", "xmark.rectangle"),
    ("restore", "Restore Thumbnail", "arrow.uturn.backward.square"),
    ("unlock-pins", "Unlock Pinned Captures", "lock.open"),
    ("close-pins", "Close Pinned Captures", "pin.slash"),
    ("previous", "Capture Previous Area", "arrow.counterclockwise.square"),
    ("timed", "Capture with Timer", "timer"),
    ("clipboard", "Open Clipboard Image", "doc.on.clipboard"),
    ("text", "Capture Text", "text.viewfinder"),
    ("colour", "Pick Colour", "eyedropper"),
    ("ruler", "Measure", "ruler"),
];

fn symbol(title: &str) -> Option<&'static str> {
    ITEMS
        .iter()
        .find(|(_, label, _)| *label == title)
        .map(|(_, _, symbol)| *symbol)
}

fn item(id: &str, shortcut: &str) -> TrayItem {
    let label = ITEMS
        .iter()
        .find(|(key, _, _)| *key == id)
        .map_or(id, |(_, label, _)| *label);
    let item = TrayItem::action(id, label);
    match shortcut.parse::<rune::Shortcut>() {
        Ok(parsed) if !shortcut.is_empty() => item.key_equivalent(parsed),
        _ => item,
    }
}

fn menu(prefs: &Prefs) -> Vec<TrayItem> {
    vec![
        item("area", &prefs.shortcut_area),
        item("region", &prefs.shortcut_region),
        item("window", &prefs.shortcut_window),
        item("fullscreen", &prefs.shortcut_fullscreen),
        item("scrolling", &prefs.shortcut_scrolling),
        item("previous", &prefs.shortcut_previous),
        item("timed", &prefs.shortcut_timed),
        item("text", &prefs.shortcut_text),
        item("colour", &prefs.shortcut_colour),
        item("ruler", &prefs.shortcut_ruler),
        TrayItem::Separator,
        item("clipboard", &prefs.shortcut_clipboard),
        item("restore", ""),
        item("unlock-pins", ""),
        item("close-pins", ""),
        TrayItem::Separator,
        item("settings", "cmd+,"),
        TrayItem::Separator,
        item("quit", "cmd+q"),
    ]
}

static TRAY: Mutex<Option<Tray>> = Mutex::new(None);

pub fn refresh(prefs: &Prefs) {
    if let Some(tray) = TRAY.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        tray.set_menu(menu(prefs));
    }
}

pub fn install(prefs: &Prefs) {
    platform::appearance::decorate_tray_menus(symbol);
    let spec = TraySpec::new("io.github.jeroenzeelmaekers.glimp", "Glimp", glyph())
        .tooltip("Glimp")
        .menu(menu(prefs))
        .menu_on_primary_click(true);
    match Tray::new(spec, |event| {
        if let TrayEvent::Menu(id) = event {
            match id.as_str() {
                "area" => hub::start(Mode::Area),
                "window" => hub::start(Mode::Window),
                "fullscreen" => hub::start(Mode::Fullscreen),
                "region" => hub::start(Mode::Region),
                "scrolling" => hub::start(Mode::Scrolling),
                "previous" => hub::start(Mode::Previous),
                "timed" => hub::start(Mode::Timed),
                "text" => hub::start(Mode::Text),
                "colour" => hub::start(Mode::Colour),
                "ruler" => hub::start(Mode::Ruler),
                "settings" => hub::open_settings(),
                "quit" => hub::quit(),
                "clipboard" => hub::open_clipboard(),
                "restore" => crate::surfaces::quick::restore(),
                "unlock-pins" => crate::surfaces::pin::unlock_all(),
                "close-pins" => crate::surfaces::pin::close_all(),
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
