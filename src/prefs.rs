use std::path::{Path, PathBuf};

use crate::platform;

pub const AREA_PADDINGS: [f32; 6] = [0.0, 4.0, 8.0, 16.0, 24.0, 32.0];

pub const THUMBNAIL_CLOSE_AFTER: [u32; 5] = [0, 5, 10, 30, 60];
pub const TIMER_DELAYS: [u32; 3] = [3, 5, 10];
pub const HISTORY_DAYS: [u32; 4] = [0, 1, 7, 30];

pub const WINDOW_PADDINGS: [f32; 3] = [24.0, 48.0, 80.0];

pub fn padding_label(points: f32) -> String {
    if points <= 0.0 {
        "None".into()
    } else {
        format!("{} pt", points as i32)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Prefs {
    pub save_dir: PathBuf,
    pub file_prefix: String,
    pub format: crate::capture::shot::Format,
    pub copy_after_capture: bool,
    pub save_after_capture: bool,
    pub show_quick_access: bool,
    pub snap_area: bool,
    pub area_padding: f32,
    pub shortcut_area: String,
    pub shortcut_window: String,
    pub shortcut_fullscreen: String,
    pub shortcut_region: String,
    pub shortcut_scrolling: String,
    pub settings_pane: String,
    pub thumbnail_close_after: u32,
    pub magnifier: bool,
    pub crosshair: bool,
    pub freeze_screen: bool,
    pub area_lock: String,
    pub last_area: Option<[f64; 4]>,
    pub shortcut_previous: String,
    pub timer_delay: u32,
    pub shortcut_timed: String,
    pub shortcut_clipboard: String,
    pub shortcut_text: String,
    pub shortcut_colour: String,
    pub shortcut_ruler: String,
    pub window_shadow: bool,
    pub window_backdrop: bool,
    pub window_backdrop_preset: usize,
    pub window_padding: f32,
    pub hide_desktop_icons: bool,
    pub history_days: u32,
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
            shortcut_area: "ctrl+shift+4".into(),
            shortcut_window: "ctrl+shift+5".into(),
            shortcut_fullscreen: "ctrl+shift+3".into(),
            shortcut_region: "ctrl+shift+2".into(),
            shortcut_scrolling: "ctrl+shift+6".into(),
            settings_pane: "general".into(),
            thumbnail_close_after: 0,
            magnifier: false,
            crosshair: false,
            freeze_screen: false,
            area_lock: "free".into(),
            last_area: None,
            shortcut_previous: String::new(),
            timer_delay: 5,
            shortcut_timed: String::new(),
            shortcut_clipboard: String::new(),
            shortcut_text: String::new(),
            shortcut_colour: String::new(),
            shortcut_ruler: String::new(),
            window_shadow: true,
            window_backdrop: false,
            window_backdrop_preset: 0,
            window_padding: WINDOW_PADDINGS[1],
            hide_desktop_icons: false,
            history_days: 7,
        }
    }
}

#[cfg_attr(test, allow(dead_code))]
impl Prefs {
    pub fn shortcut(&self, mode: crate::capture::Mode) -> &str {
        use crate::capture::Mode;
        match mode {
            Mode::Area => &self.shortcut_area,
            Mode::Window => &self.shortcut_window,
            Mode::Fullscreen => &self.shortcut_fullscreen,
            Mode::Region => &self.shortcut_region,
            Mode::Scrolling => &self.shortcut_scrolling,
            Mode::Previous => &self.shortcut_previous,
            Mode::Timed => &self.shortcut_timed,
            Mode::Text => &self.shortcut_text,
            Mode::Colour => &self.shortcut_colour,
            Mode::Ruler => &self.shortcut_ruler,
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
            Mode::Previous => &mut self.shortcut_previous,
            Mode::Timed => &mut self.shortcut_timed,
            Mode::Text => &mut self.shortcut_text,
            Mode::Colour => &mut self.shortcut_colour,
            Mode::Ruler => &mut self.shortcut_ruler,
        }
    }

    pub fn path() -> PathBuf {
        platform::paths::support_dir().join("prefs.conf")
    }

    pub fn load() -> Prefs {
        std::fs::read_to_string(Prefs::path())
            .map(|text| Prefs::parse(&text))
            .unwrap_or_default()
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

    pub fn parse(text: &str) -> Prefs {
        let mut p = Prefs::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let (key, value) = (key.trim(), value.trim());
            let flag = || matches!(value, "true" | "1" | "yes");
            match key {
                "save_dir" if !value.is_empty() => p.save_dir = PathBuf::from(value),
                "file_prefix" => p.file_prefix = value.into(),
                "format" => p.format = crate::capture::shot::Format::from_id(value),
                "copy_after_capture" => p.copy_after_capture = flag(),
                "save_after_capture" => p.save_after_capture = flag(),
                "show_quick_access" => p.show_quick_access = flag(),
                "snap_area" => p.snap_area = flag(),
                "area_padding" => {
                    p.area_padding = value
                        .parse::<f32>()
                        .ok()
                        .filter(|v| v.is_finite())
                        .map_or(0.0, |v| v.clamp(0.0, 64.0))
                }
                "shortcut_area" => p.shortcut_area = value.into(),
                "shortcut_window" => p.shortcut_window = value.into(),
                "shortcut_fullscreen" => p.shortcut_fullscreen = value.into(),
                "shortcut_region" => p.shortcut_region = value.into(),
                "shortcut_scrolling" => p.shortcut_scrolling = value.into(),
                "settings_pane" if !value.is_empty() => p.settings_pane = value.into(),
                "thumbnail_close_after" => p.thumbnail_close_after = value.parse::<u32>().map_or(0, |v| v.min(3600)),
                "magnifier" => p.magnifier = flag(),
                "crosshair" => p.crosshair = flag(),
                "freeze_screen" => p.freeze_screen = flag(),
                "area_lock" if !value.is_empty() => p.area_lock = value.into(),
                "last_area" => p.last_area = parse_area(value),
                "shortcut_previous" => p.shortcut_previous = value.into(),
                "timer_delay" => p.timer_delay = value.parse::<u32>().map_or(5, |v| v.clamp(1, 60)),
                "shortcut_timed" => p.shortcut_timed = value.into(),
                "shortcut_clipboard" => p.shortcut_clipboard = value.into(),
                "shortcut_text" => p.shortcut_text = value.into(),
                "shortcut_colour" => p.shortcut_colour = value.into(),
                "shortcut_ruler" => p.shortcut_ruler = value.into(),
                "window_shadow" => p.window_shadow = flag(),
                "window_backdrop" => p.window_backdrop = flag(),
                "window_backdrop_preset" => p.window_backdrop_preset = value.parse::<usize>().map_or(0, |v| v.min(64)),
                "window_padding" => p.window_padding = window_padding(value),
                "hide_desktop_icons" => p.hide_desktop_icons = flag(),
                "history_days" => p.history_days = value.parse::<u32>().map_or(7, |v| v.min(365)),
                _ => {}
            }
        }
        p
    }

    pub fn serialize(&self) -> String {
        format!(
            "save_dir = {}\nfile_prefix = {}\nformat = {}\ncopy_after_capture = {}\nsave_after_capture = {}\nshow_quick_access = {}\nsnap_area = {}\narea_padding = {}\nshortcut_area = {}\nshortcut_window = {}\nshortcut_fullscreen = {}\nshortcut_region = {}\nshortcut_scrolling = {}\nsettings_pane = {}\nthumbnail_close_after = {}\nmagnifier = {}\ncrosshair = {}\nfreeze_screen = {}\narea_lock = {}\nlast_area = {}\nshortcut_previous = {}\ntimer_delay = {}\nshortcut_timed = {}\nshortcut_clipboard = {}\nshortcut_text = {}\nshortcut_colour = {}\nshortcut_ruler = {}\nhide_desktop_icons = {}\n",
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
            self.thumbnail_close_after,
            self.magnifier,
            self.crosshair,
            self.freeze_screen,
            self.area_lock,
            self.last_area
                .map(|a| a.map(|v| v.to_string()).join(","))
                .unwrap_or_default(),
            self.shortcut_previous,
            self.timer_delay,
            self.shortcut_timed,
            self.shortcut_clipboard,
            self.shortcut_text,
            self.shortcut_colour,
            self.shortcut_ruler,
            self.hide_desktop_icons,
        ) + &format!(
            "window_shadow = {}\nwindow_backdrop = {}\nwindow_backdrop_preset = {}\nwindow_padding = {}\n",
            self.window_shadow, self.window_backdrop, self.window_backdrop_preset, self.window_padding,
        ) + &format!("history_days = {}\n", self.history_days)
    }
}

fn window_padding(value: &str) -> f32 {
    value
        .parse::<f32>()
        .ok()
        .filter(|v| v.is_finite())
        .map_or(WINDOW_PADDINGS[1], |v| {
            WINDOW_PADDINGS
                .into_iter()
                .min_by(|a, b| (a - v).abs().total_cmp(&(b - v).abs()))
                .unwrap_or(WINDOW_PADDINGS[1])
        })
}

fn parse_area(value: &str) -> Option<[f64; 4]> {
    let n: Vec<f64> = value.split(',').filter_map(|v| v.trim().parse().ok()).collect();
    match n.as_slice() {
        &[x, y, w, h] if [x, y, w, h].iter().all(|v| v.is_finite()) && w >= 1.0 && h >= 1.0 => Some([x, y, w, h]),
        _ => None,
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
            thumbnail_close_after: 10,
            magnifier: true,
            crosshair: true,
            freeze_screen: true,
            area_lock: "16:9".into(),
            last_area: Some([-1440.0, 25.5, 640.0, 400.0]),
            shortcut_previous: "alt+p".into(),
            timer_delay: 10,
            shortcut_timed: "alt+t".into(),
            shortcut_clipboard: "alt+v".into(),
            shortcut_text: "alt+shift+t".into(),
            shortcut_colour: "alt+shift+c".into(),
            shortcut_ruler: "alt+shift+r".into(),
            window_shadow: false,
            window_backdrop: true,
            window_backdrop_preset: 3,
            window_padding: 80.0,
            hide_desktop_icons: true,
            history_days: 30,
        };
        assert_eq!(Prefs::parse(&p.serialize()), p);
    }

    #[test]
    fn tolerates_junk_and_unknown_keys() {
        let p = Prefs::parse("nonsense\nfuture_key = 3\ncopy_after_capture = false\n = \n");
        assert!(!p.copy_after_capture);
        assert_eq!(p.file_prefix, "Glimp", "defaults fill the rest");
    }

    #[test]
    fn a_thumbnail_stays_until_closed_unless_told_otherwise() {
        assert_eq!(Prefs::default().thumbnail_close_after, 0);
        assert_eq!(Prefs::parse("thumbnail_close_after = 30").thumbnail_close_after, 30);
        assert_eq!(Prefs::parse("thumbnail_close_after = soon").thumbnail_close_after, 0);
        assert_eq!(
            Prefs::parse("thumbnail_close_after = 99999").thumbnail_close_after,
            3600
        );
    }

    #[test]
    fn a_broken_previous_area_is_forgotten() {
        assert_eq!(Prefs::parse("last_area = 1,2,3").last_area, None);
        assert_eq!(Prefs::parse("last_area = 1,2,0,4").last_area, None);
        assert_eq!(
            Prefs::parse("last_area = 1,2,30,40").last_area,
            Some([1.0, 2.0, 30.0, 40.0])
        );
    }

    #[test]
    fn captures_are_kept_a_week_unless_told_otherwise() {
        assert_eq!(Prefs::default().history_days, 7);
        assert_eq!(Prefs::parse("history_days = 0").history_days, 0);
        assert_eq!(Prefs::parse("history_days = soon").history_days, 7);
        assert_eq!(Prefs::parse("history_days = 9999").history_days, 365);
    }

    #[test]
    fn the_timer_delay_is_kept_within_a_minute() {
        assert_eq!(Prefs::parse("timer_delay = 0").timer_delay, 1);
        assert_eq!(Prefs::parse("timer_delay = 600").timer_delay, 60);
        assert_eq!(Prefs::parse("timer_delay = soon").timer_delay, 5);
    }

    #[test]
    fn a_window_keeps_its_shadow_on_a_clear_background_unless_told_otherwise() {
        let p = Prefs::default();
        assert!(p.window_shadow && !p.window_backdrop);
        assert_eq!(p.window_padding, WINDOW_PADDINGS[1]);
        assert_eq!(Prefs::parse("window_padding = wide").window_padding, WINDOW_PADDINGS[1]);
        assert_eq!(Prefs::parse("window_padding = 9000").window_padding, 80.0);
        assert_eq!(Prefs::parse("window_padding = 30").window_padding, 24.0);
        assert_eq!(Prefs::parse("window_backdrop_preset = lots").window_backdrop_preset, 0);
    }
}
