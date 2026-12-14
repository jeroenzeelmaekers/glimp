//! A captured image: straight-alpha RGBA8 pixels plus the scale they were captured at.

use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The file formats captures can be saved in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Png,
    Jpeg,
    Heic,
    /// Lossless WebP: pixel-exact like PNG, and usually smaller.
    Webp,
    Avif,
}

impl Format {
    pub const ALL: [Format; 5] = [Format::Png, Format::Jpeg, Format::Heic, Format::Webp, Format::Avif];

    pub fn label(self) -> &'static str {
        match self {
            Format::Png => "PNG",
            Format::Jpeg => "JPEG",
            Format::Heic => "HEIC",
            Format::Webp => "WebP",
            Format::Avif => "AVIF",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Format::Png => "png",
            Format::Jpeg => "jpg",
            Format::Heic => "heic",
            Format::Webp => "webp",
            Format::Avif => "avif",
        }
    }

    /// The name the preferences file keeps.
    pub fn id(self) -> &'static str {
        self.extension()
    }

    pub fn from_id(id: &str) -> Format {
        match id.to_ascii_lowercase().as_str() {
            "jpg" | "jpeg" => Format::Jpeg,
            "heic" => Format::Heic,
            "webp" => Format::Webp,
            "avif" => Format::Avif,
            _ => Format::Png,
        }
    }

    /// The Uniform Type Identifier ImageIO writes it under.
    pub fn uti(self) -> &'static str {
        match self {
            Format::Png => "public.png",
            Format::Jpeg => "public.jpeg",
            Format::Heic => "public.heic",
            Format::Webp => "org.webmproject.webp",
            Format::Avif => "public.avif",
        }
    }
}

#[derive(Clone)]
pub struct Shot {
    pub width: u32,
    pub height: u32,
    /// Straight (not premultiplied) RGBA, row-major, top row first.
    pub rgba: Arc<[u8]>,
    /// Device pixels per point at capture time (2.0 on a Retina display).
    pub scale: f32,
    /// Known to have no transparent pixel, as a display capture is: the passes that exist only
    /// for transparency (premultiplying, un-premultiplying, alpha-weighted averaging) are
    /// skipped. False when it isn't known.
    pub opaque: bool,
}

impl Shot {
    pub fn new(width: u32, height: u32, rgba: Vec<u8>, scale: f32) -> Shot {
        debug_assert_eq!(rgba.len(), width as usize * height as usize * 4);
        Shot { width, height, rgba: rgba.into(), scale, opaque: false }
    }

    /// A shot over pixels that are already shared: nothing is copied.
    pub fn from_shared(width: u32, height: u32, rgba: Arc<[u8]>, scale: f32, opaque: bool) -> Shot {
        debug_assert_eq!(rgba.len(), width as usize * height as usize * 4);
        Shot { width, height, rgba, scale, opaque }
    }

    /// `len` zeroed bytes to draw a shot into, in the allocation the shot will keep. A `Vec`
    /// would be copied on its way into the `Arc`: for a 5K display that is 59 MB moved twice.
    /// The pages come zeroed from the system, untouched until something is drawn into them.
    #[allow(unsafe_code)]
    pub fn buffer(len: usize) -> Arc<[u8]> {
        // SAFETY: every bit pattern, zero included, is a valid `u8`.
        unsafe { Arc::<[u8]>::new_zeroed_slice(len).assume_init() }
    }

    /// The pixels of `buffer`, to fill in before anything else holds it.
    pub fn pixels_mut(buffer: &mut Arc<[u8]>) -> &mut [u8] {
        Arc::get_mut(buffer).expect("a buffer nothing else holds yet")
    }

    /// The size in points.
    pub fn point_size(&self) -> (f32, f32) {
        (self.width as f32 / self.scale, self.height as f32 / self.scale)
    }

    /// The sub-image at `[x, y, w, h]` device pixels, clamped to the image.
    pub fn crop(&self, [x, y, w, h]: [usize; 4]) -> Shot {
        let x = x.min(self.width as usize - 1);
        let y = y.min(self.height as usize - 1);
        let w = w.clamp(1, self.width as usize - x);
        let h = h.clamp(1, self.height as usize - y);
        if (x, y, w, h) == (0, 0, self.width as usize, self.height as usize) {
            return self.clone();
        }
        let mut out = Shot::buffer(w * h * 4);
        let stride = self.width as usize * 4;
        for (row, line) in (y..y + h).zip(Shot::pixels_mut(&mut out).chunks_exact_mut(w * 4)) {
            line.copy_from_slice(&self.rgba[row * stride + x * 4..row * stride + (x + w) * 4]);
        }
        Shot::from_shared(w as u32, h as u32, out, self.scale, self.opaque)
    }

    /// A copy scaled down (box filter) to fit inside `max_w` × `max_h` device pixels. Never
    /// scales up.
    pub fn thumbnail(&self, max_w: u32, max_h: u32) -> Shot {
        let k = (self.width as f32 / max_w as f32).max(self.height as f32 / max_h as f32);
        if k <= 1.0 {
            return self.clone();
        }
        let (w, h) = (((self.width as f32 / k).round() as u32).max(1), ((self.height as f32 / k).round() as u32).max(1));
        let (w, h) = (w as usize, h as usize);
        let (sw, sh) = (self.width as usize, self.height as usize);
        let mut buffer = Shot::buffer(w * h * 4);
        let out = Shot::pixels_mut(&mut buffer);
        let stride = sw * 4;
        // Each thumbnail column's span of source columns, worked out once rather than per row.
        let spans: Vec<(usize, usize)> = (0..w)
            .map(|tx| {
                let x0 = tx * sw / w;
                (x0, ((tx + 1) * sw).div_ceil(w).clamp(x0 + 1, sw))
            })
            .collect();
        for (ty, line) in out.chunks_exact_mut(w * 4).enumerate() {
            let y0 = ty * sh / h;
            let y1 = ((ty + 1) * sh).div_ceil(h).clamp(y0 + 1, sh);
            let rows = &self.rgba[y0 * stride..y1 * stride];
            for (px_out, &(x0, x1)) in line.chunks_exact_mut(4).zip(&spans) {
                let n = ((y1 - y0) * (x1 - x0)) as u32;
                if self.opaque {
                    // No transparency to weight by: plain sums, which fit in 32 bits for any
                    // block a thumbnail averages (255 × 16 million pixels).
                    let mut acc = [0u32; 3];
                    for row in rows.chunks_exact(stride) {
                        for px in row[x0 * 4..x1 * 4].chunks_exact(4) {
                            acc[0] += px[0] as u32;
                            acc[1] += px[1] as u32;
                            acc[2] += px[2] as u32;
                        }
                    }
                    px_out.copy_from_slice(&[(acc[0] / n) as u8, (acc[1] / n) as u8, (acc[2] / n) as u8, 255]);
                    continue;
                }
                // Average premultiplied so transparent pixels don't bleed their colour.
                let mut acc = [0u64; 4];
                for row in rows.chunks_exact(stride) {
                    for px in row[x0 * 4..x1 * 4].chunks_exact(4) {
                        let a = px[3] as u64;
                        acc[0] += px[0] as u64 * a;
                        acc[1] += px[1] as u64 * a;
                        acc[2] += px[2] as u64 * a;
                        acc[3] += a;
                    }
                }
                if acc[3] > 0 {
                    px_out[0] = (acc[0] / acc[3]) as u8;
                    px_out[1] = (acc[1] / acc[3]) as u8;
                    px_out[2] = (acc[2] / acc[3]) as u8;
                }
                px_out[3] = (acc[3] / n as u64) as u8;
            }
        }
        Shot::from_shared(w as u32, h as u32, buffer, self.scale / k, self.opaque)
    }

    /// PNG bytes, tagged with the capture's pixel density so Preview shows a Retina shot at its
    /// point size.
    pub fn png(&self) -> Result<Vec<u8>, String> {
        let mut out = Vec::with_capacity(self.rgba.len() / 4);
        {
            let mut enc = png::Encoder::new(&mut out, self.width, self.height);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            enc.set_compression(png::Compression::Fast);
            enc.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
            // 72 points per inch at `scale` pixels per point, in pixels per metre.
            let ppm = (72.0 * self.scale as f64 / 0.0254).round() as u32;
            enc.set_pixel_dims(Some(png::PixelDimensions { xppu: ppm, yppu: ppm, unit: png::Unit::Meter }));
            let mut writer = enc.write_header().map_err(|e| e.to_string())?;
            writer.write_image_data(&self.rgba).map_err(|e| e.to_string())?;
        }
        Ok(out)
    }

    /// The image in `format`. PNG keeps transparency; JPEG has none, so a window's transparent
    /// corners and shadow are laid on white.
    pub fn encode(&self, format: Format) -> Result<Vec<u8>, String> {
        match format {
            Format::Png => self.png(),
            // macOS reads WebP but can't write it: encode it here, losslessly.
            Format::Webp => self.webp(),
            _ => crate::platform::encode_image(self, format),
        }
    }

    fn webp(&self) -> Result<Vec<u8>, String> {
        let mut out = Vec::with_capacity(self.rgba.len() / 4);
        image_webp::WebPEncoder::new(&mut out)
            .encode(&self.rgba, self.width, self.height, image_webp::ColorType::Rgba8)
            .map_err(|e| e.to_string())?;
        Ok(out)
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
    let stamp = crate::platform::timestamp();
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

    fn checker() -> Shot {
        // 4×2: the pixel at (x, y) is [x, y, 0, 255].
        let mut px = Vec::new();
        for y in 0..2u8 {
            for x in 0..4u8 {
                px.extend_from_slice(&[x, y, 0, 255]);
            }
        }
        Shot::new(4, 2, px, 2.0)
    }

    #[test]
    fn crop_takes_the_right_pixels_and_clamps() {
        let c = checker().crop([1, 1, 2, 1]);
        assert_eq!((c.width, c.height), (2, 1));
        assert_eq!(&c.rgba[..], &[1, 1, 0, 255, 2, 1, 0, 255]);
        let edge = checker().crop([3, 1, 10, 10]);
        assert_eq!((edge.width, edge.height), (1, 1));
        assert_eq!(&edge.rgba[..], &[3, 1, 0, 255]);
    }

    #[test]
    fn png_round_trips() {
        let s = checker();
        let bytes = s.png().unwrap();
        let mut reader = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().unwrap();
        let mut buf = vec![0; reader.output_buffer_size()];
        let info = reader.next_frame(&mut buf).unwrap();
        assert_eq!((info.width, info.height), (4, 2));
        assert_eq!(&buf[..info.buffer_size()], &s.rgba[..]);
    }

    #[test]
    fn thumbnail_fits_and_keeps_aspect() {
        let s = Shot::new(400, 200, vec![200; 400 * 200 * 4], 2.0);
        let t = s.thumbnail(100, 100);
        assert_eq!((t.width, t.height), (100, 50));
        assert!(t.rgba.iter().all(|&b| b == 200), "a flat image stays flat");
        assert_eq!(t.point_size(), s.point_size(), "the point size is unchanged");
        let same = s.thumbnail(1000, 1000);
        assert_eq!((same.width, same.height), (400, 200), "never scales up");
    }

    #[test]
    fn an_opaque_shot_thumbnails_exactly_as_the_general_path_does() {
        let mut px = Vec::new();
        for y in 0..90u32 {
            for x in 0..160u32 {
                px.extend_from_slice(&[(x * 3 + y) as u8, (y * 5) as u8, (x ^ y) as u8, 255]);
            }
        }
        let general = Shot::new(160, 90, px, 2.0);
        let opaque = Shot { opaque: true, ..general.clone() };
        let (a, b) = (general.thumbnail(48, 48), opaque.thumbnail(48, 48));
        assert_eq!((a.width, a.height), (b.width, b.height));
        assert_eq!(&a.rgba[..], &b.rgba[..]);
        assert!(b.opaque && !a.opaque);
    }

    #[test]
    fn a_buffer_is_zeroed_and_shared_without_a_copy() {
        let mut buffer = Shot::buffer(4 * 2 * 4);
        assert!(buffer.iter().all(|&b| b == 0));
        Shot::pixels_mut(&mut buffer)[5] = 9;
        let at = buffer.as_ptr();
        let shot = Shot::from_shared(4, 2, buffer, 1.0, true);
        assert_eq!((shot.rgba.as_ptr(), shot.rgba[5]), (at, 9));
        assert_eq!(shot.crop([0, 0, 4, 2]).rgba.as_ptr(), at, "a crop to the whole image shares it");
    }

    #[test]
    fn file_names_drop_an_empty_prefix() {
        assert_eq!(file_name("Glimp", "2026-12-14 at 15.42.10", Format::Png), "Glimp 2026-12-14 at 15.42.10.png");
        assert_eq!(file_name("  ", "2026-12-14 at 15.42.10", Format::Jpeg), "2026-12-14 at 15.42.10.jpg");
        assert_eq!(file_name("Shot", "x", Format::Heic), "Shot x.heic");
    }

    #[test]
    fn formats_round_trip_through_their_ids() {
        for f in Format::ALL {
            assert_eq!(Format::from_id(f.id()), f);
        }
        assert_eq!(Format::from_id("JPEG"), Format::Jpeg);
        assert_eq!(Format::from_id("bmp"), Format::Png, "unknown formats fall back to PNG");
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
            let back = crate::platform::decode_image(&bytes).unwrap_or_else(|e| panic!("{format:?}: {e}"));
            assert_eq!((back.width, back.height), (48, 32), "{format:?}");
            let mid = ((16 * 48 + 24) * 4) as usize;
            let off = (0..3).map(|c| (back.rgba[mid + c] as i32 - shot.rgba[mid + c] as i32).abs()).max().unwrap();
            assert!(off <= 12, "{format:?} keeps the colours: off by {off}");
        }
        let webp = crate::platform::decode_image(&shot.encode(Format::Webp).unwrap()).unwrap();
        // Lossless: every alpha, and every visible pixel's colour, comes back exactly. (A fully
        // transparent pixel has no colour to keep; the decoder reports it as black.)
        for (a, b) in webp.rgba.chunks_exact(4).zip(shot.rgba.chunks_exact(4)) {
            assert_eq!(a[3], b[3], "WebP keeps transparency exactly");
            if b[3] > 0 {
                assert_eq!(a, b, "WebP is lossless");
            }
        }
        let jpeg = crate::platform::decode_image(&shot.encode(Format::Jpeg).unwrap()).unwrap();
        assert!(jpeg.rgba[..4].iter().take(3).all(|&c| c > 230), "JPEG lays transparency on white: {:?}", &jpeg.rgba[..4]);
    }

    #[test]
    fn point_size_divides_by_scale() {
        assert_eq!(checker().point_size(), (2.0, 1.0));
    }
}
