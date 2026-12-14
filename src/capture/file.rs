//! A shot as a file: encoding it in the format asked for, naming it, and writing it.
//!
//! PNG and WebP are encoded here; the other formats go through ImageIO (`platform::image`).

use std::path::{Path, PathBuf};

use super::shot::{Format, Shot};
use crate::platform;

impl Shot {
    /// The image in `format`. PNG keeps transparency; JPEG has none, so a window's transparent
    /// corners and shadow are laid on white.
    pub fn encode(&self, format: Format) -> Result<Vec<u8>, String> {
        match format {
            Format::Png => self.png(),
            // macOS reads WebP but can't write it: encode it here, losslessly.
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

/// A file name for a capture taken at `stamp`: `Glimp 2026-12-14 at 15.42.10.png`, or without
/// the prefix when it is empty.
pub fn file_name(prefix: &str, stamp: &str, format: Format) -> String {
    let prefix = prefix.trim();
    if prefix.is_empty() { format!("{stamp}.{}", format.extension()) } else { format!("{prefix} {stamp}.{}", format.extension()) }
}

/// `~/Desktop/Glimp 2026-12-14 at 15.42.10.png`, made unique if the name is taken.
pub fn default_path(dir: &Path, prefix: &str, format: Format) -> PathBuf {
    let stamp = platform::timestamp();
    let mut path = dir.join(file_name(prefix, &stamp, format));
    let mut n = 2;
    while path.exists() {
        path = dir.join(file_name(prefix, &format!("{stamp} ({n})"), format));
        n += 1;
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_drop_an_empty_prefix() {
        assert_eq!(file_name("Glimp", "2026-12-14 at 15.42.10", Format::Png), "Glimp 2026-12-14 at 15.42.10.png");
        assert_eq!(file_name("  ", "2026-12-14 at 15.42.10", Format::Jpeg), "2026-12-14 at 15.42.10.jpg");
        assert_eq!(file_name("Shot", "x", Format::Heic), "Shot x.heic");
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
            let off = (0..3).map(|c| (back.rgba[mid + c] as i32 - shot.rgba[mid + c] as i32).abs()).max().unwrap();
            assert!(off <= 12, "{format:?} keeps the colours: off by {off}");
        }
        let webp = platform::image::decode_image(&shot.encode(Format::Webp).unwrap()).unwrap();
        // Lossless: every alpha, and every visible pixel's colour, comes back exactly. (A fully
        // transparent pixel has no colour to keep; the decoder reports it as black.)
        for (a, b) in webp.rgba.chunks_exact(4).zip(shot.rgba.chunks_exact(4)) {
            assert_eq!(a[3], b[3], "WebP keeps transparency exactly");
            if b[3] > 0 {
                assert_eq!(a, b, "WebP is lossless");
            }
        }
        let jpeg = platform::image::decode_image(&shot.encode(Format::Jpeg).unwrap()).unwrap();
        assert!(jpeg.rgba[..4].iter().take(3).all(|&c| c > 230), "JPEG lays transparency on white: {:?}", &jpeg.rgba[..4]);
    }
}
