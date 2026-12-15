use std::path::{Path, PathBuf};

use super::shot::{Format, Shot};
use crate::platform;

impl Shot {
    pub fn encode(&self, format: Format) -> Result<Vec<u8>, String> {
        match format {
            Format::Png => self.png(),
            Format::Webp => self.webp(),
            _ => platform::image::encode_image(self, format),
        }
    }

    pub fn save(&self, path: &Path, format: Format) -> Result<(), String> {
        let bytes = self.encode(format)?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
    }

    pub fn save_png(&self, path: &Path) -> Result<(), String> {
        let bytes = self.png()?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
    }
}

pub const TOKENS: [&str; 4] = ["{date}", "{time}", "{app}", "{counter}"];

pub fn is_template(name: &str) -> bool {
    TOKENS.iter().any(|token| name.contains(token))
}

pub fn stem(template: &str, stamp: &str, app: &str, counter: u32) -> String {
    let template = template.trim();
    if !is_template(template) {
        return if template.is_empty() {
            stamp.to_string()
        } else {
            format!("{template} {stamp}")
        };
    }
    let (date, time) = stamp.split_once(" at ").unwrap_or((stamp, ""));
    let filled = template
        .replace("{date}", date)
        .replace("{time}", time)
        .replace("{app}", app.trim())
        .replace("{counter}", &counter.to_string())
        .replace(['/', ':'], "-");
    let tidy = filled.split_whitespace().collect::<Vec<_>>().join(" ");
    let tidy = tidy.trim_matches(|c: char| c == '-' || c == '_' || c == '.' || c.is_whitespace());
    if tidy.is_empty() {
        stamp.to_string()
    } else {
        tidy.to_string()
    }
}

pub fn file_name(template: &str, stamp: &str, format: Format) -> String {
    format!("{}.{}", stem(template, stamp, "", 1), format.extension())
}

pub fn default_path(dir: &Path, template: &str, format: Format) -> PathBuf {
    let app = platform::apps::front_app_name().unwrap_or_default();
    path_in(dir, template, &platform::timestamp(), &app, format)
}

pub fn path_in(dir: &Path, template: &str, stamp: &str, app: &str, format: Format) -> PathBuf {
    let ext = format.extension();
    let counts = is_template(template) && template.contains("{counter}");
    let mut counter = 1;
    let mut path = dir.join(format!("{}.{ext}", stem(template, stamp, app, counter)));
    while counts && path.exists() && counter < 100_000 {
        counter += 1;
        path = dir.join(format!("{}.{ext}", stem(template, stamp, app, counter)));
    }
    let base = stem(template, stamp, app, counter);
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("{base} ({n}).{ext}"));
        n += 1;
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_drop_an_empty_prefix() {
        assert_eq!(
            file_name("Glimp", "2026-12-14 at 15.42.10", Format::Png),
            "Glimp 2026-12-14 at 15.42.10.png"
        );
        assert_eq!(
            file_name("  ", "2026-12-14 at 15.42.10", Format::Jpeg),
            "2026-12-14 at 15.42.10.jpg"
        );
        assert_eq!(file_name("Shot", "x", Format::Heic), "Shot x.heic");
    }

    #[test]
    fn a_template_fills_in_its_tokens() {
        let stamp = "2026-12-14 at 15.42.10";
        assert_eq!(
            stem("{app} {date} {time} #{counter}", stamp, "Safari", 3),
            "Safari 2026-12-14 15.42.10 #3"
        );
        assert_eq!(
            stem("{app} - {date}", stamp, "", 1),
            "2026-12-14",
            "an empty app leaves no gap"
        );
        assert_eq!(
            stem("{app}/{time}", stamp, "A:B", 1),
            "A-B-15.42.10",
            "no path separators"
        );
        assert_eq!(stem("{app}", stamp, "", 1), stamp, "a name never ends up empty");
    }

    #[test]
    fn the_counter_takes_the_first_free_number() {
        let dir = std::env::temp_dir().join(format!("glimp-counter-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let stamp = "2026-12-14 at 15.42.10";
        let first = path_in(&dir, "Shot {counter}", stamp, "", Format::Png);
        assert_eq!(first.file_name().unwrap(), "Shot 1.png");
        std::fs::write(&first, b"").unwrap();
        std::fs::write(dir.join("Shot 2.png"), b"").unwrap();
        let third = path_in(&dir, "Shot {counter}", stamp, "", Format::Png);
        assert_eq!(third.file_name().unwrap(), "Shot 3.png");
        let legacy = path_in(&dir, "Glimp", stamp, "", Format::Png);
        std::fs::write(&legacy, b"").unwrap();
        assert_eq!(
            path_in(&dir, "Glimp", stamp, "", Format::Png).file_name().unwrap(),
            "Glimp 2026-12-14 at 15.42.10 (2).png",
            "a plain prefix is named and numbered as before"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_format_encodes_and_decodes() {
        let mut px = Vec::new();
        for y in 0..32u32 {
            for x in 0..48u32 {
                px.extend_from_slice(&[(x * 5) as u8, (y * 7) as u8, 128, if x < 4 { 0 } else { 255 }]);
            }
        }
        let shot = Shot::new(48, 32, px, 2.0);
        for format in Format::ALL {
            let bytes = shot.encode(format).unwrap_or_else(|e| panic!("{format:?}: {e}"));
            let back = platform::image::decode_image(&bytes).unwrap_or_else(|e| panic!("{format:?}: {e}"));
            assert_eq!((back.width, back.height), (48, 32), "{format:?}");
            let mid = ((16 * 48 + 24) * 4) as usize;
            let off = (0..3)
                .map(|c| (back.rgba[mid + c] as i32 - shot.rgba[mid + c] as i32).abs())
                .max()
                .unwrap();
            assert!(off <= 12, "{format:?} keeps the colours: off by {off}");
        }
        let webp = platform::image::decode_image(&shot.encode(Format::Webp).unwrap()).unwrap();
        for (a, b) in webp.rgba.as_chunks::<4>().0.iter().zip(shot.rgba.as_chunks::<4>().0) {
            assert_eq!(a[3], b[3], "WebP keeps transparency exactly");
            if b[3] > 0 {
                assert_eq!(a, b, "WebP is lossless");
            }
        }
        let jpeg = platform::image::decode_image(&shot.encode(Format::Jpeg).unwrap()).unwrap();
        assert!(
            jpeg.rgba[..4].iter().take(3).all(|&c| c > 230),
            "JPEG lays transparency on white: {:?}",
            &jpeg.rgba[..4]
        );
    }
}
