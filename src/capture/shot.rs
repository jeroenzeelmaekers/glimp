use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Png,
    Jpeg,
    Heic,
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
    pub rgba: Arc<[u8]>,
    pub scale: f32,
    pub opaque: bool,
}

impl Shot {
    pub fn new(width: u32, height: u32, rgba: Vec<u8>, scale: f32) -> Shot {
        debug_assert_eq!(rgba.len(), width as usize * height as usize * 4);
        Shot {
            width,
            height,
            rgba: rgba.into(),
            scale,
            opaque: false,
        }
    }

    pub fn from_shared(width: u32, height: u32, rgba: Arc<[u8]>, scale: f32, opaque: bool) -> Shot {
        debug_assert_eq!(rgba.len(), width as usize * height as usize * 4);
        Shot {
            width,
            height,
            rgba,
            scale,
            opaque,
        }
    }

    #[allow(unsafe_code)]
    pub fn buffer(len: usize) -> Arc<[u8]> {
        unsafe { Arc::<[u8]>::new_zeroed_slice(len).assume_init() }
    }

    pub fn pixels_mut(buffer: &mut Arc<[u8]>) -> &mut [u8] {
        Arc::get_mut(buffer).expect("a buffer nothing else holds yet")
    }

    pub fn point_size(&self) -> (f32, f32) {
        (self.width as f32 / self.scale, self.height as f32 / self.scale)
    }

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

    pub fn crop_points(&self, origin: [f64; 2], area: [f64; 4]) -> Option<Shot> {
        let s = self.scale as f64;
        let x0 = ((area[0] - origin[0]) * s).round();
        let y0 = ((area[1] - origin[1]) * s).round();
        let x1 = ((area[0] + area[2] - origin[0]) * s).round().min(self.width as f64);
        let y1 = ((area[1] + area[3] - origin[1]) * s).round().min(self.height as f64);
        let (x0, y0) = (x0.max(0.0), y0.max(0.0));
        (x1 - x0 >= 1.0 && y1 - y0 >= 1.0)
            .then(|| self.crop([x0 as usize, y0 as usize, (x1 - x0) as usize, (y1 - y0) as usize]))
    }

    pub fn thumbnail(&self, max_w: u32, max_h: u32) -> Shot {
        let k = (self.width as f32 / max_w as f32).max(self.height as f32 / max_h as f32);
        if k <= 1.0 {
            return self.clone();
        }
        let (w, h) = (
            ((self.width as f32 / k).round() as u32).max(1),
            ((self.height as f32 / k).round() as u32).max(1),
        );
        let (w, h) = (w as usize, h as usize);
        let (sw, sh) = (self.width as usize, self.height as usize);
        let mut buffer = Shot::buffer(w * h * 4);
        let out = Shot::pixels_mut(&mut buffer);
        let stride = sw * 4;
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
            for (px_out, &(x0, x1)) in line.as_chunks_mut::<4>().0.iter_mut().zip(&spans) {
                let n = ((y1 - y0) * (x1 - x0)) as u32;
                if self.opaque {
                    let mut acc = [0u32; 3];
                    for row in rows.chunks_exact(stride) {
                        for px in row[x0 * 4..x1 * 4].as_chunks::<4>().0 {
                            acc[0] += px[0] as u32;
                            acc[1] += px[1] as u32;
                            acc[2] += px[2] as u32;
                        }
                    }
                    px_out.copy_from_slice(&[(acc[0] / n) as u8, (acc[1] / n) as u8, (acc[2] / n) as u8, 255]);
                    continue;
                }
                let mut acc = [0u64; 4];
                for row in rows.chunks_exact(stride) {
                    for px in row[x0 * 4..x1 * 4].as_chunks::<4>().0 {
                        let a = px[3] as u64;
                        acc[0] += px[0] as u64 * a;
                        acc[1] += px[1] as u64 * a;
                        acc[2] += px[2] as u64 * a;
                        acc[3] += a;
                    }
                }
                for c in 0..3 {
                    if let Some(v) = acc[c].checked_div(acc[3]) {
                        px_out[c] = v as u8;
                    }
                }
                px_out[3] = (acc[3] / n as u64) as u8;
            }
        }
        Shot::from_shared(w as u32, h as u32, buffer, self.scale / k, self.opaque)
    }

    pub fn png(&self) -> Result<Vec<u8>, String> {
        let mut out = Vec::with_capacity(self.rgba.len() / 4);
        {
            let mut enc = png::Encoder::new(&mut out, self.width, self.height);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            enc.set_compression(png::Compression::Fast);
            enc.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
            let ppm = (72.0 * self.scale as f64 / 0.0254).round() as u32;
            enc.set_pixel_dims(Some(png::PixelDimensions {
                xppu: ppm,
                yppu: ppm,
                unit: png::Unit::Meter,
            }));
            let mut writer = enc.write_header().map_err(|e| e.to_string())?;
            writer.write_image_data(&self.rgba).map_err(|e| e.to_string())?;
        }
        Ok(out)
    }

    pub(super) fn webp(&self) -> Result<Vec<u8>, String> {
        let mut out = Vec::with_capacity(self.rgba.len() / 4);
        image_webp::WebPEncoder::new(&mut out)
            .encode(&self.rgba, self.width, self.height, image_webp::ColorType::Rgba8)
            .map_err(|e| e.to_string())?;
        Ok(out)
    }
}

#[inline]
pub fn luma(r: u8, g: u8, b: u8) -> u8 {
    ((r as u32 * 54 + g as u32 * 183 + b as u32 * 19) >> 8) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checker() -> Shot {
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
        let opaque = Shot {
            opaque: true,
            ..general.clone()
        };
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
        assert_eq!(
            shot.crop([0, 0, 4, 2]).rgba.as_ptr(),
            at,
            "a crop to the whole image shares it"
        );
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
    fn point_size_divides_by_scale() {
        assert_eq!(checker().point_size(), (2.0, 1.0));
    }

    #[test]
    fn a_frozen_display_is_cut_in_points() {
        let shot = Shot::new(200, 100, vec![7; 200 * 100 * 4], 2.0);
        let part = shot
            .crop_points([-100.0, 0.0], [-90.0, 10.0, 20.0, 5.0])
            .expect("inside");
        assert_eq!((part.width, part.height), (40, 10));
        assert!(
            shot.crop_points([0.0, 0.0], [500.0, 10.0, 20.0, 5.0]).is_none(),
            "off the display"
        );
    }
}
