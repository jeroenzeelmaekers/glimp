use crate::capture::shot::Shot;
use crate::editor::render::{self, BACKDROPS, Backdrop};
use crate::platform;
use crate::prefs::Prefs;

pub const BACKDROP_ANGLE: f32 = render::BACKDROP_ANGLE;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub shadow: bool,
    pub backdrop: Option<Backdrop>,
}

impl Look {
    pub fn from(p: &Prefs) -> Look {
        Look {
            shadow: p.window_shadow,
            backdrop: p.window_backdrop.then(|| Backdrop {
                preset: p.window_backdrop_preset % BACKDROPS.len(),
                padding: p.window_padding,
                radius: 0.0,
                shadow: false,
            }),
        }
    }

    pub fn capture(&self, id: u32) -> Result<Shot, String> {
        self.finish(platform::screen::capture_window(id, self.shadow)?)
    }

    fn finish(&self, window: Shot) -> Result<Shot, String> {
        match &self.backdrop {
            Some(backdrop) => render::with_backdrop(&window, backdrop),
            None => Ok(window),
        }
    }
}

pub fn backdrop_swatches() -> impl Iterator<Item = (&'static str, Vec<(f32, [u8; 3])>)> {
    BACKDROPS
        .iter()
        .enumerate()
        .map(|(i, (name, _, _))| (*name, render::backdrop_stops(i)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window_with_clear_corners(w: u32, h: u32, scale: f32) -> Shot {
        let mut px = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                let corner = (x < 4 || x >= w - 4) && (y < 4 || y >= h - 4);
                let rim = !corner && (x < 4 || x >= w - 4 || y < 4 || y >= h - 4);
                px.extend_from_slice(&match (corner, rim) {
                    (true, _) => [0, 0, 0, 0],
                    (_, true) => [0, 0, 0, 128],
                    _ => [255, 255, 255, 255],
                });
            }
        }
        Shot::new(w, h, px, scale)
    }

    fn pixel(s: &Shot, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * s.width + x) * 4) as usize;
        s.rgba[i..i + 4].try_into().unwrap()
    }

    #[test]
    fn a_window_on_a_clear_background_keeps_every_pixel() {
        let window = window_with_clear_corners(40, 30, 2.0);
        let look = Look::from(&Prefs::default());
        assert_eq!(look.backdrop, None);
        assert!(look.shadow, "the shadow is kept by default");
        let out = look.finish(window.clone()).unwrap();
        assert_eq!((out.width, out.height), (40, 30));
        assert_eq!(&out.rgba[..], &window.rgba[..]);
        assert_eq!(pixel(&out, 0, 0)[3], 0, "the corner stays transparent");
    }

    #[test]
    fn a_window_on_a_backdrop_is_padded_and_shows_the_backdrop_through_its_clear_parts() {
        let prefs = Prefs {
            window_backdrop: true,
            window_backdrop_preset: 5,
            window_padding: 24.0,
            ..Prefs::default()
        };
        let look = Look::from(&prefs);
        let window = window_with_clear_corners(40, 30, 2.0);
        let out = look.finish(window).unwrap();
        let pad = 48;
        assert_eq!(
            (out.width, out.height),
            (40 + 2 * pad, 30 + 2 * pad),
            "24 pt of padding at 2× on every side"
        );
        assert!(out.opaque, "the backdrop fills every pixel");
        assert_eq!(
            pixel(&out, pad + 20, pad + 15),
            [255, 255, 255, 255],
            "the window sits in the middle"
        );
        let (_, from, _) = BACKDROPS[5];
        let corner = pixel(&out, pad, pad);
        assert_eq!(corner[3], 255);
        assert!(
            corner.iter().zip(from).all(|(a, b)| a.abs_diff(b) < 24),
            "the backdrop shows through the window's clear corner: {corner:?}"
        );
        let rim = pixel(&out, pad + 20, pad);
        let behind = pixel(&out, pad + 20, pad - 2);
        assert!(
            rim[0] < behind[0] && rim[0] > 0,
            "a half-clear edge darkens the backdrop without hiding it: {rim:?} over {behind:?}"
        );
    }

    #[test]
    fn the_backdrop_follows_the_settings_and_never_rounds_or_shades_the_window_itself() {
        let prefs = Prefs {
            window_shadow: false,
            window_backdrop: true,
            window_backdrop_preset: BACKDROPS.len() + 2,
            window_padding: 80.0,
            ..Prefs::default()
        };
        let look = Look::from(&prefs);
        assert!(!look.shadow);
        assert_eq!(
            look.backdrop,
            Some(Backdrop {
                preset: 2,
                padding: 80.0,
                radius: 0.0,
                shadow: false,
            }),
            "an unknown preset wraps round, and the window's own corners and shadow are kept"
        );
        assert_eq!(backdrop_swatches().count(), BACKDROPS.len());
    }
}
