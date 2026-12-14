//! Prepared editor states for headless snapshots (`--scene`) and `--render-demo`.

use crate::capture::shot::Shot;

use super::annot::{Annotation, PALETTE, Tool, WIDTHS};
use super::render::Backdrop;
use super::{Editor, Pop, export, init};

/// The demo session exported to an image: the export path, end to end, without a screen.
pub fn render_demo() -> Result<Shot, String> {
    let mut e = init();
    demo(&mut e);
    let (shot, doc) = e.snapshot().ok_or("no capture")?;
    export(&shot, &doc)
}

/// The demo with a background, for checking that the editor and the export agree on it.
pub fn render_demo_backdrop() -> Result<Shot, String> {
    let mut e = init();
    demo_backdrop(&mut e);
    let (shot, doc) = e.snapshot().ok_or("no capture")?;
    export(&shot, &doc)
}

/// A sample session for snapshots: a gradient "capture" with one of each annotation.
pub fn demo(s: &mut Editor) {
    let (w, h) = (1280u32, 800u32);
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let stripe = if (x / 8) % 2 == 0 { 18 } else { 0 };
            px.extend_from_slice(&[(40 + x * 60 / w) as u8 + stripe, (70 + y * 80 / h) as u8, (150 + x * 70 / w) as u8, 255]);
        }
    }
    s.load(Shot::new(w, h, px, 2.0));
    let mut add = |tool: Tool, a: [f32; 2], b: [f32; 2], color: usize, filled: bool| {
        let mut ann = Annotation::new(tool, a, PALETTE[color].1, WIDTHS[1]);
        ann.b = b;
        ann.filled = filled;
        match tool {
            Tool::Text => ann.text = "Ship this".into(),
            Tool::Counter => ann.number = s.next_number(),
            Tool::Pen => ann.points = (0..40).map(|i| [a[0] + i as f32 * 3.0, a[1] + (i as f32 * 0.5).sin() * 12.0]).collect(),
            _ => {}
        }
        s.place(ann);
    };
    add(Tool::Pixelate, [380.0, 60.0], [560.0, 140.0], 0, false);
    add(Tool::Blur, [60.0, 190.0], [200.0, 250.0], 0, false);
    add(Tool::Arrow, [80.0, 320.0], [240.0, 270.0], 0, false);
    add(Tool::Rect, [60.0, 50.0], [280.0, 160.0], 4, false);
    add(Tool::Rect, [230.0, 190.0], [290.0, 240.0], 5, true);
    add(Tool::Ellipse, [330.0, 190.0], [520.0, 320.0], 3, false);
    add(Tool::Highlight, [60.0, 340.0], [300.0, 370.0], 2, false);
    add(Tool::Line, [340.0, 350.0], [560.0, 350.0], 7, false);
    add(Tool::Pen, [420.0, 250.0], [0.0, 0.0], 1, false);
    add(Tool::Text, [300.0, 30.0], [0.0, 0.0], 7, false);
    add(Tool::Counter, [60.0, 50.0], [0.0, 0.0], 0, false);
    add(Tool::Counter, [330.0, 200.0], [0.0, 0.0], 0, false);
    s.undo_stack.clear();
}

/// The demo with the ellipse selected.
pub fn demo_select(s: &mut Editor) {
    demo(s);
    s.set_tool(Tool::Select);
    s.selected = s.doc.items.iter().position(|a| a.tool == Tool::Ellipse);
}

/// The demo with the Style popover open.
pub fn demo_style(s: &mut Editor) {
    demo(s);
    s.popover = Some(Pop::Style);
}

/// The demo part-way through a crop.
pub fn demo_crop(s: &mut Editor) {
    demo(s);
    s.set_tool(Tool::Crop);
    s.crop_draft = Some([40.0, 20.0, 400.0, 260.0]);
}

/// The demo cropped, spotlit and set on a background.
pub fn demo_backdrop(s: &mut Editor) {
    demo(s);
    let mut spot = Annotation::new(Tool::Spotlight, [40.0, 30.0], PALETTE[0].1, WIDTHS[1]);
    spot.b = [300.0, 180.0];
    s.place(spot);
    s.doc.crop = Some([20.0, 10.0, 580.0, 370.0]);
    s.doc.backdrop = Some(Backdrop { preset: 2, ..Backdrop::default() });
    s.undo_stack.clear();
}
