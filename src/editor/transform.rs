use rune::TextEdit;

use crate::capture::shot::Shot;

use super::annot::{Annotation, Tool, rect_of};
use super::{Editor, render};

pub const MAX_SIDE: u32 = 16_384;
pub const SCALES: [(&str, u32); 3] = [("25%", 25), ("50%", 50), ("75%", 75)];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    Left,
    Right,
    FlipH,
    FlipV,
}

impl Turn {
    pub fn label(self) -> &'static str {
        match self {
            Turn::Left => "Rotate Left",
            Turn::Right => "Rotate Right",
            Turn::FlipH => "Flip Horizontal",
            Turn::FlipV => "Flip Vertical",
        }
    }

    fn swaps_sides(self) -> bool {
        matches!(self, Turn::Left | Turn::Right)
    }

    pub fn point(self, (w, h): (f32, f32), [x, y]: [f32; 2]) -> [f32; 2] {
        match self {
            Turn::Right => [h - y, x],
            Turn::Left => [y, w - x],
            Turn::FlipH => [w - x, y],
            Turn::FlipV => [x, h - y],
        }
    }

    pub fn rect(self, size: (f32, f32), [x, y, w, h]: [f32; 4]) -> [f32; 4] {
        rect_of(self.point(size, [x, y]), self.point(size, [x + w, y + h]))
    }

    pub fn annotation(self, size: (f32, f32), ann: &mut Annotation) {
        if ann.tool == Tool::Text {
            let [x, y, w, h] = ann.bounds();
            let [cx, cy] = self.point(size, [x + w / 2.0, y + h / 2.0]);
            ann.translate([cx - w / 2.0 - x, cy - h / 2.0 - y]);
            return;
        }
        for p in [&mut ann.a, &mut ann.b]
            .into_iter()
            .chain(ann.bend.as_mut())
            .chain(ann.points.iter_mut())
        {
            *p = self.point(size, *p);
        }
        if let Some(picture) = &mut ann.picture {
            *picture = super::annot::Picture::new(self.pixels(&picture.shot));
        }
    }

    pub fn pixels(self, shot: &Shot) -> Shot {
        let (w, h) = (shot.width as usize, shot.height as usize);
        let (nw, nh) = if self.swaps_sides() { (h, w) } else { (w, h) };
        let mut buffer = Shot::buffer(w * h * 4);
        let out = Shot::pixels_mut(&mut buffer);
        for (y, row) in shot.rgba.chunks_exact(w * 4).enumerate() {
            for (x, px) in row.as_chunks::<4>().0.iter().enumerate() {
                let (nx, ny) = match self {
                    Turn::Right => (h - 1 - y, x),
                    Turn::Left => (y, w - 1 - x),
                    Turn::FlipH => (w - 1 - x, y),
                    Turn::FlipV => (x, h - 1 - y),
                };
                out[(ny * nw + nx) * 4..][..4].copy_from_slice(px);
            }
        }
        Shot::from_shared(nw as u32, nh as u32, buffer, shot.scale, shot.opaque)
    }
}

pub fn scaled_size(shot: &Shot, width: u32) -> Option<(u32, u32)> {
    let height = (shot.height as f64 * width as f64 / shot.width as f64).round() as u32;
    (width > 0 && height > 0 && width <= MAX_SIDE && height <= MAX_SIDE).then_some((width, height))
}

impl Editor {
    pub fn turn(&mut self, turn: Turn) {
        self.commit_text();
        let Some(shot) = self.shot.clone() else { return };
        if self.tool == Tool::Crop {
            return;
        }
        let size = shot.point_size();
        self.checkpoint();
        for ann in &mut self.doc.items {
            turn.annotation(size, ann);
        }
        self.doc.crop = self.doc.crop.map(|c| turn.rect(size, c));
        self.set_shot(turn.pixels(&shot));
    }

    pub fn resize_to(&mut self, width: u32) -> bool {
        self.commit_text();
        let Some(shot) = self.shot.clone() else { return false };
        let Some((w, h)) = scaled_size(&shot, width) else {
            return false;
        };
        if (w, h) == (shot.width, shot.height) {
            return false;
        }
        match render::resampled(&shot, w, h) {
            Ok(out) => {
                self.checkpoint();
                self.set_shot(out);
                true
            }
            Err(_) => false,
        }
    }

    pub fn resize_percent(&mut self, percent: u32) -> bool {
        let Some(width) = self.shot.as_ref().map(|s| s.width) else {
            return false;
        };
        self.resize_to(((width as f64 * percent as f64) / 100.0).round() as u32)
    }

    pub(super) fn fill_size_fields(&mut self) {
        let (w, h) = self.shot.as_ref().map_or((0, 0), |s| (s.width, s.height));
        self.size_w = TextEdit::new(w.to_string().as_str());
        self.size_h = TextEdit::new(h.to_string().as_str());
    }

    pub(super) fn width_typed(&mut self) {
        let height = self
            .shot
            .as_ref()
            .zip(self.size_w.text.trim().parse::<u32>().ok())
            .and_then(|(shot, w)| scaled_size(shot, w));
        if let Some((_, h)) = height {
            self.size_h = TextEdit::new(h.to_string().as_str());
        }
    }

    pub(super) fn height_typed(&mut self) {
        let width = self
            .shot
            .as_ref()
            .zip(self.size_h.text.trim().parse::<u32>().ok())
            .filter(|(_, h)| *h > 0)
            .map(|(shot, h)| (shot.width as f64 * h as f64 / shot.height as f64).round() as u32);
        if let Some(w) = width {
            self.size_w = TextEdit::new(w.to_string().as_str());
        }
    }

    pub(super) fn apply_typed_size(&mut self) -> bool {
        match self.size_w.text.trim().parse::<u32>() {
            Ok(w) => self.resize_to(w),
            Err(_) => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numbered(w: u32, h: u32) -> Shot {
        let px = (0..w * h).flat_map(|i| [i as u8, 0, 0, 255]).collect();
        Shot::new(w, h, px, 1.0)
    }

    fn red(s: &Shot, x: u32, y: u32) -> u8 {
        s.rgba[((y * s.width + x) * 4) as usize]
    }

    #[test]
    fn pixels_follow_the_turn() {
        let s = numbered(3, 2);
        let r = Turn::Right.pixels(&s);
        assert_eq!((r.width, r.height), (2, 3));
        assert_eq!(red(&r, 1, 0), red(&s, 0, 0), "the top-left goes to the top-right");
        assert_eq!(red(&r, 0, 2), red(&s, 2, 1), "the bottom-right goes to the bottom-left");
        let l = Turn::Left.pixels(&s);
        assert_eq!(red(&l, 0, 2), red(&s, 0, 0), "the top-left goes to the bottom-left");
        assert_eq!(&Turn::Left.pixels(&r).rgba[..], &s.rgba[..], "left undoes right");
        let f = Turn::FlipH.pixels(&s);
        assert_eq!((red(&f, 0, 0), red(&f, 2, 1)), (red(&s, 2, 0), red(&s, 0, 1)));
        let v = Turn::FlipV.pixels(&s);
        assert_eq!(red(&v, 1, 0), red(&s, 1, 1));
    }

    #[test]
    fn points_follow_the_pixels() {
        let size = (300.0, 200.0);
        assert_eq!(Turn::Right.point(size, [10.0, 20.0]), [180.0, 10.0]);
        assert_eq!(Turn::Left.point(size, [10.0, 20.0]), [20.0, 290.0]);
        assert_eq!(Turn::FlipH.point(size, [10.0, 20.0]), [290.0, 20.0]);
        assert_eq!(Turn::FlipV.point(size, [10.0, 20.0]), [10.0, 180.0]);
        assert_eq!(
            Turn::Right.rect(size, [10.0, 20.0, 50.0, 30.0]),
            [150.0, 10.0, 30.0, 50.0]
        );
    }

    #[test]
    fn text_turns_about_its_centre_and_stays_upright() {
        let mut t = Annotation::new(Tool::Text, [10.0, 10.0], [0, 0, 0], 4.0);
        t.text = "Hello".into();
        let [x, y, w, h] = t.bounds();
        Turn::FlipH.annotation((200.0, 100.0), &mut t);
        let [nx, ny, nw, nh] = t.bounds();
        assert_eq!((nw, nh), (w, h));
        assert!((nx + nw / 2.0 - (200.0 - x - w / 2.0)).abs() < 1e-3 && (ny - y).abs() < 1e-3);
    }

    #[test]
    fn a_bend_follows_the_turn() {
        let mut arrow = Annotation::new(Tool::Arrow, [0.0, 0.0], [0, 0, 0], 4.0);
        arrow.b = [100.0, 0.0];
        arrow.bend = Some([50.0, 40.0]);
        Turn::FlipV.annotation((200.0, 100.0), &mut arrow);
        assert_eq!(arrow.bend, Some([50.0, 60.0]));
    }

    #[test]
    fn a_width_keeps_the_aspect_ratio() {
        let s = numbered(400, 300);
        assert_eq!(scaled_size(&s, 200), Some((200, 150)));
        assert_eq!(scaled_size(&s, 0), None);
        assert_eq!(scaled_size(&s, MAX_SIDE + 1), None);
    }
}
