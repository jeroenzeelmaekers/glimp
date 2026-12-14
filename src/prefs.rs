//! User preferences, kept as `key = value` lines in
//! `~/Library/Application Support/Glimp/prefs.conf`.

use std::path::{Path, PathBuf};

use crate::platform;

/// The padding choices for area captures, in points.
pub const AREA_PADDINGS: [f32; 6] = [0.0, 4.0, 8.0, 16.0, 24.0, 32.0];

/// `8 pt`, or `None` for no padding.
pub fn padding_label(points: f32) -> String {
    if points <= 0.0 { "None".into() } else { format!("{} pt", points as i32) }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Prefs {
    /// Where captures are saved.
    pub save_dir: PathBuf,
    /// File name prefix: `Glimp 2026-12-14 at 15.42.10.png`. Empty for none.
    pub file_prefix: String,
    /// The format captures are saved in.
    pub format: crate::capture::shot::Format,
    pub copy_after_capture: bool,
    pub save_after_capture: bool,
    /// Show the floating thumbnail after a capture.
    pub show_quick_access: bool,
    /// Area selections snap to windows, display edges and lines on screen.
    pub snap_area: bool,
    /// Extra room captured around an area selection, in points (one of `AREA_PADDINGS`).
    pub area_padding: f32,
    pub shortcut_area: String,
    pub shortcut_window: String,
    pub shortcut_fullscreen: String,
    pub shortcut_region: String,
    pub shortcut_scrolling: String,
    /// The Settings pane that was showing last, to reopen on.
    pub settings_pane: String,
}

impl Default for Prefs {
    fn default() -> Prefs {
        Prefs {
            save_dir: platform::paths::desktop_dir(),
            file_prefix: "Glimp".into(),
            format: crate::capture::shot::Format::Png,
            copy_after_capture: true,
            save_after_capture: false,
            show_quick_access: true,
            snap_area: true,
            area_padding: 0.0,
            // ⌘⇧3/4/5 belong to macOS's own screenshot tool; these mirror them with ⌃.
            shortcut_area: "ctrl+shift+4".into(),
            shortcut_window: "ctrl+shift+5".into(),
            shortcut_fullscreen: "ctrl+shift+3".into(),
            shortcut_region: "ctrl+shift+2".into(),
            shortcut_scrolling: "ctrl+shift+6".into(),
            settings_pane: "general".into(),
        }
    }
}

// Saving is skipped under test, so tests never touch the real file.
#[cfg_attr(test, allow(dead_code))]
impl Prefs {
    /// The shortcut string for a capture mode (`ctrl+shift+4`; empty for none).
    pub fn shortcut(&self, mode: crate::capture::Mode) -> &str {
        use crate::capture::Mode;
        match mode {
            Mode::Area => &self.shortcut_area,
            Mode::Window => &self.shortcut_window,
            Mode::Fullscreen => &self.shortcut_fullscreen,
            Mode::Region => &self.shortcut_region,
            Mode::Scrolling => &self.shortcut_scrolling,
        }
    }

    pub fn shortcut_mut(&mut self, mode: crate::capture::Mode) -> &mut String {
        use crate::capture::Mode;
        match mode {
            Mode::Area => &mut self.shortcut_area,
            Mode::Window => &mut self.shortcut_window,
            Mode::Fullscreen => &mut self.shortcut_fullscreen,
            Mode::Region => &mut self.shortcut_region,
            Mode::Scrolling => &mut self.shortcut_scrolling,
        }
    }

    pub fn path() -> PathBuf {
        platform::paths::support_dir().join("prefs.conf")
    }

    pub fn load() -> Prefs {
        std::fs::read_to_string(Prefs::path()).map(|text| Prefs::parse(&text)).unwrap_or_default()
    }

    pub fn save(&self) -> std::io::Result<()> {
        self.save_to(&Prefs::path())
    }

    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(path, self.serialize())
    }

    /// Unknown keys and malformed lines are ignored, so an older or newer file still loads.
    pub fn parse(text: &str) -> Prefs {
        let mut p = Prefs::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else { continue };
            let (key, value) = (key.trim(), value.trim());
            let flag = || matches!(value, "true" | "1" | "yes");
            match key {
                "save_dir" if !value.is_empty() => p.save_dir = PathBuf::from(value),
                // An empty prefix is a choice: no prefix.
                "file_prefix" => p.file_prefix = value.into(),
                "format" => p.format = crate::capture::shot::Format::from_id(value),
                "copy_after_capture" => p.copy_after_capture = flag(),
                "save_after_capture" => p.save_after_capture = flag(),
                "show_quick_access" => p.show_quick_access = flag(),
                "snap_area" => p.snap_area = flag(),
                "area_padding" => p.area_padding = value.parse::<f32>().ok().filter(|v| v.is_finite()).map_or(0.0, |v| v.clamp(0.0, 64.0)),
                "shortcut_area" => p.shortcut_area = value.into(),
                "shortcut_window" => p.shortcut_window = value.into(),
                "shortcut_fullscreen" => p.shortcut_fullscreen = value.into(),
                "shortcut_region" => p.shortcut_region = value.into(),
                "shortcut_scrolling" => p.shortcut_scrolling = value.into(),
                "settings_pane" if !value.is_empty() => p.settings_pane = value.into(),
                _ => {}
            }
        }
        p
    }

    pub fn serialize(&self) -> String {
        format!(
            "save_dir = {}\nfile_prefix = {}\nformat = {}\ncopy_after_capture = {}\nsave_after_capture = {}\nshow_quick_access = {}\nsnap_area = {}\narea_padding = {}\nshortcut_area = {}\nshortcut_window = {}\nshortcut_fullscreen = {}\nshortcut_region = {}\nshortcut_scrolling = {}\nsettings_pane = {}\n",
            self.save_dir.display(),
            self.file_prefix,
            self.format.id(),
            self.copy_after_capture,
            self.save_after_capture,
            self.show_quick_access,
            self.snap_area,
            self.area_padding,
            self.shortcut_area,
            self.shortcut_window,
            self.shortcut_fullscreen,
            self.shortcut_region,
            self.shortcut_scrolling,
            self.settings_pane,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        let p = Prefs {
            save_dir: PathBuf::from("/tmp/shots with spaces"),
            file_prefix: "".into(),
            format: crate::capture::shot::Format::Heic,
            copy_after_capture: false,
            save_after_capture: true,
            show_quick_access: false,
            snap_area: false,
            area_padding: 16.0,
            shortcut_area: "cmd+shift+4".into(),
            shortcut_window: "f6".into(),
            shortcut_fullscreen: "".into(),
            shortcut_region: "alt+r".into(),
            shortcut_scrolling: "alt+s".into(),
            settings_pane: "shortcuts".into(),
        };
        assert_eq!(Prefs::parse(&p.serialize()), p);
    }

    #[test]
    fn tolerates_junk_and_unknown_keys() {
        let p = Prefs::parse("nonsense\nfuture_key = 3\ncopy_after_capture = false\n = \n");
        assert!(!p.copy_after_capture);
        assert_eq!(p.file_prefix, "Glimp", "defaults fill the rest");
    }
}
