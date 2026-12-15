use std::sync::Arc;

use rune::{Color, El, ImageFilter, Pixels, PixelsWrap, el};

use crate::capture::shot::Shot;
use crate::ui::theme::Theme;

pub const LENS: f32 = 120.0;
pub const ZOOM: f32 = 10.0;
const LENS_GAP: f32 = 24.0;
const LENS_BELOW_READOUT: f32 = 52.0;

#[derive(Clone)]
pub struct Still {
    pub shot: Arc<Shot>,
    pub pixels: Pixels,
    pub frozen: bool,
}

impl Still {
    pub fn new(shot: Arc<Shot>, frozen: bool) -> Still {
        let pixels = Pixels::from_shared(shot.width, shot.height, shot.rgba.clone());
        Still { shot, pixels, frozen }
    }
}

pub fn demo_still(size: (f32, f32), frozen: bool) -> Still {
    let (w, h) = (size.0.max(1.0) as u32, size.1.max(1.0) as u32);
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let tile = ((x / 4) + (y / 4)) % 2 == 0;
            let (r, g, b) = if tile {
                (236, 238, 242)
            } else {
                (40 + (x % 200) as u8, 110, 200)
            };
            rgba.extend_from_slice(&[r, g, b, 255]);
        }
    }
    Still::new(Arc::new(Shot::new(w, h, rgba, 1.0)), frozen)
}

pub fn lens_origin([px, py]: [f32; 2], (sw, sh): (f32, f32)) -> [f32; 2] {
    let x = if px + LENS_GAP + LENS <= sw {
        px + LENS_GAP
    } else {
        px - LENS_GAP - LENS
    };
    let y = if py + LENS_BELOW_READOUT + LENS <= sh {
        py + LENS_BELOW_READOUT
    } else {
        py - LENS_GAP - LENS
    };
    [x.max(0.0), y.max(0.0)]
}

pub fn magnifier(still: &Still, at: [f32; 2], stage: (f32, f32), light: Color, dark: Color, t: &Theme) -> El {
    let [x, y] = lens_origin(at, stage);
    let (iw, ih) = still.shot.point_size();
    let half = LENS / 2.0;
    let image = [
        half - (at[0] + 0.5) * ZOOM,
        half - (at[1] + 0.5) * ZOOM,
        iw * ZOOM,
        ih * ZOOM,
    ];
    el().key("magnifier")
        .absolute(x, y)
        .size(LENS, LENS)
        .radius(half)
        .fill(t.window)
        .pixels_wrap(&still.pixels, image, PixelsWrap::Extend)
        .image_filter(ImageFilter::Nearest)
        .border(2.0, light)
        .outline(1.0, 0.0, dark)
        .inert()
        .child(
            el().key("magnifier-pixel")
                .absolute(half - ZOOM / 2.0, half - ZOOM / 2.0)
                .size(ZOOM, ZOOM)
                .border(1.0, light)
                .outline(1.0, 0.0, dark)
                .inert(),
        )
}

pub fn crosshair([px, py]: [f32; 2], (sw, sh): (f32, f32), light: Color, dark: Color) -> [El; 2] {
    [
        el().key("cross-v")
            .absolute(px, 0.0)
            .size(1.0, sh)
            .fill(light)
            .outline(0.5, 0.0, dark)
            .inert(),
        el().key("cross-h")
            .absolute(0.0, py)
            .size(sw, 1.0)
            .fill(light)
            .outline(0.5, 0.0, dark)
            .inert(),
    ]
}

pub fn backdrop(still: &Still, (sw, sh): (f32, f32)) -> El {
    el().key("frozen")
        .absolute(0.0, 0.0)
        .size(sw, sh)
        .pixels(&still.pixels)
        .inert()
}
