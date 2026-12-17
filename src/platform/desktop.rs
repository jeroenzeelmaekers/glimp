use std::sync::atomic::{AtomicBool, Ordering};

use objc2::rc::Retained;
use objc2_screen_capture_kit::{SCShareableContent, SCWindow};

use super::ffi::CGWindowLevelForKey;

const FINDER: &str = "com.apple.finder";
const DESKTOP_ICON_LEVEL_KEY: i32 = 18;

static HIDE_ICONS: AtomicBool = AtomicBool::new(false);

pub fn hide_icons(hide: bool) {
    HIDE_ICONS.store(hide, Ordering::Relaxed);
}

pub(crate) fn icons_to_leave_out(content: &SCShareableContent) -> Vec<Retained<SCWindow>> {
    if !HIDE_ICONS.load(Ordering::Relaxed) {
        return Vec::new();
    }
    let icon_level = unsafe { CGWindowLevelForKey(DESKTOP_ICON_LEVEL_KEY) } as isize;
    unsafe { content.windows() }
        .iter()
        .filter(|w| is_finder_icons(w, icon_level))
        .collect()
}

fn is_finder_icons(window: &SCWindow, icon_level: isize) -> bool {
    let layer = unsafe { window.windowLayer() };
    let owner = unsafe { window.owningApplication() };
    layer == icon_level && owner.is_some_and(|app| unsafe { app.bundleIdentifier() }.to_string() == FINDER)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_icons_sit_above_the_wallpaper_and_below_every_window() {
        const WALLPAPER_LEVEL_KEY: i32 = 2;
        let icons = unsafe { CGWindowLevelForKey(DESKTOP_ICON_LEVEL_KEY) };
        let wallpaper = unsafe { CGWindowLevelForKey(WALLPAPER_LEVEL_KEY) };
        assert!(wallpaper < icons && icons < 0, "{wallpaper} {icons}");
    }
}
