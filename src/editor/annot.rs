//! Annotations: what the editor draws over a capture, and the geometry both the on-screen
//! preview and the full-resolution export are built from, so the two always agree.
//!
//! All coordinates are image points (pixels divided by the capture's scale), top-left origin.

use crate::capture::shot::Shot;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    /// Pick, move, resize and delete what is already drawn.
    Select,
    Crop,
    Arrow,
    Line,
    Rect,
    Ellipse,
    Pen,
    Highlight,
    Text,
    Counter,
    Pixelate,
    Blur,
    /// Dims everything outside the dragged region.
    Spotlight,
}

impl Tool {
    pub const ALL: [Tool; 13] = [
        Tool::Select,
        Tool::Crop,
        Tool::Arrow,
        Tool::Line,
        Tool::Rect,
        Tool::Ellipse,
        Tool::Pen,
        Tool::Highlight,
        Tool::Text,
        Tool::Counter,
        Tool::Pixelate,
        Tool::Blur,
        Tool::Spotlight,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Tool::Select => "Select",
            Tool::Crop => "Crop",
            Tool::Arrow => "Arrow",
            Tool::Line => "Line",
            Tool::Rect => "Rectangle",
            Tool::Ellipse => "Ellipse",
            Tool::Pen => "Pen",
            Tool::Highlight => "Highlighter",
            Tool::Text => "Text",
            Tool::Counter => "Counter",
            Tool::Pixelate => "Pixelate",
            Tool::Blur => "Blur",
            Tool::Spotlight => "Spotlight",
        }
    }

    /// The key that selects the tool, shown in its tooltip.
    pub fn key(self) -> char {
        match self {
            Tool::Select => 'v',
            Tool::Crop => 'c',
            Tool::Arrow => 'a',
            Tool::Line => 'l',
            Tool::Rect => 'r',
            Tool::Ellipse => 'o',
            Tool::Pen => 'p',
            Tool::Highlight => 'h',
            Tool::Text => 't',
            Tool::Counter => 'n',
            Tool::Pixelate => 'x',
            Tool::Blur => 'b',
            Tool::Spotlight => 's',
        }
    }

    pub fn for_key(c: char) -> Option<Tool> {
        Tool::ALL.into_iter().find(|t| t.key() == c.to_ascii_lowercase())
    }

    /// Tools whose shape is the rectangle between two points.
    pub fn is_box(self) -> bool {
        matches!(self, Tool::Rect | Tool::Ellipse | Tool::Highlight | Tool::Pixelate | Tool::Blur | Tool::Spotlight)
    }

    /// Whether Fill applies.
    pub fn can_fill(self) -> bool {
        matches!(self, Tool::Rect | Tool::Ellipse)
    }

    /// Drawing order: redactions lie under the spotlight's dimming, and marks sit on top.
    pub fn layer(self) -> u8 {
        match self {
            Tool::Pixelate | Tool::Blur => 0,
            Tool::Spotlight => 1,
            _ => 2,
        }
    }
}

/// The marker colours: the system palette, plus black and white.
pub const PALETTE: [(&str, [u8; 3]); 8] = [
    ("Red", [0xFF, 0x3B, 0x30]),
    ("Orange", [0xFF, 0x95, 0x00]),
    ("Yellow", [0xFF, 0xCC, 0x00]),
    ("Green", [0x34, 0xC7, 0x59]),
    ("Blue", [0x00, 0x7A, 0xFF]),
    ("Purple", [0xAF, 0x52, 0xDE]),
    ("Black", [0x00, 0x00, 0x00]),
    ("White", [0xFF, 0xFF, 0xFF]),
];

/// Stroke weights, in image points.
pub const WIDTHS: [f32; 3] = [2.0, 4.0, 7.0];

/// The highlighter's opacity.
pub const HIGHLIGHT_ALPHA: f32 = 0.38;
/// The side of one pixelation cell, in image points.
pub const PIXEL_CELL: f32 = 10.0;
/// How dark the spotlight makes everything outside it.
pub const SPOTLIGHT_DIM: f32 = 0.55;
/// The blur's strength, in image points.
pub const BLUR_RADIUS: f32 = 7.0;

/// Which end of an annotation a resize handle moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grab {
    A,
    B,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Annotation {
    pub tool: Tool,
    /// Two-point tools: the drag's start and end. Text and Counter: `a` is the anchor.
    pub a: [f32; 2],
    pub b: [f32; 2],
    /// Pen only: the stroke.
    pub points: Vec<[f32; 2]>,
    pub color: [u8; 3],
    pub width: f32,
    pub text: String,
    /// Counter only.
    pub number: u32,
    /// Rectangle and Ellipse: solid instead of outlined.
    pub filled: bool,
}

impl Annotation {
    pub fn new(tool: Tool, at: [f32; 2], color: [u8; 3], width: f32) -> Annotation {
        Annotation { tool, a: at, b: at, points: if tool == Tool::Pen { vec![at] } else { Vec::new() }, color, width, text: String::new(), number: 0, filled: false }
    }

    /// `[x, y, w, h]` spanned by the two points.
    pub fn rect(&self) -> [f32; 4] {
        rect_of(self.a, self.b)
    }

    /// Whether the annotation is too small to be anything but a stray click.
    pub fn is_degenerate(&self) -> bool {
        match self.tool {
            Tool::Text => self.text.trim().is_empty(),
            Tool::Counter => false,
            Tool::Pen => self.points.len() < 2,
            Tool::Arrow | Tool::Line => dist(self.a, self.b) < 4.0,
            _ => {
                let r = self.rect();
                r[2] < 4.0 || r[3] < 4.0
            }
        }
    }

    /// The text size for a Text annotation, from the stroke weight.
    pub fn font_size(&self) -> f32 {
        12.0 + self.width * 3.0
    }

    /// A counter badge's radius.
    pub fn counter_radius(&self) -> f32 {
        9.0 + self.width * 1.5
    }

    /// The smallest rectangle around everything the annotation draws.
    pub fn bounds(&self) -> [f32; 4] {
        match self.tool {
            Tool::Pen => {
                let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
                for p in &self.points {
                    lo = [lo[0].min(p[0]), lo[1].min(p[1])];
                    hi = [hi[0].max(p[0]), hi[1].max(p[1])];
                }
                if self.points.is_empty() { [self.a[0], self.a[1], 0.0, 0.0] } else { [lo[0], lo[1], hi[0] - lo[0], hi[1] - lo[1]] }
            }
            Tool::Text => {
                let (w, h) = super::typeset::text_size(&self.text, self.font_size());
                [self.a[0], self.a[1], w, h]
            }
            Tool::Counter => {
                let r = self.counter_radius();
                [self.a[0] - r, self.a[1] - r, r * 2.0, r * 2.0]
            }
            _ => self.rect(),
        }
    }

    /// Whether a press at `p` lands on the annotation, within `slop` points. Outlines are hit
    /// on their stroke, not their empty middle, so what is behind them stays reachable.
    pub fn hit(&self, p: [f32; 2], slop: f32) -> bool {
        let reach = self.width / 2.0 + slop;
        match self.tool {
            Tool::Arrow | Tool::Line => segment_dist(p, self.a, self.b) <= reach,
            Tool::Pen => self.points.windows(2).any(|s| segment_dist(p, s[0], s[1]) <= reach),
            Tool::Rect if !self.filled => {
                let [x, y, w, h] = self.rect();
                let inside = |g: f32| p[0] >= x - g && p[0] <= x + w + g && p[1] >= y - g && p[1] <= y + h + g;
                inside(reach) && !(w > 2.0 * reach && h > 2.0 * reach && inside(-reach))
            }
            Tool::Ellipse if !self.filled => {
                let [x, y, w, h] = self.rect();
                let (rx, ry) = ((w / 2.0).max(0.5), (h / 2.0).max(0.5));
                let d = (((p[0] - x - rx) / rx).powi(2) + ((p[1] - y - ry) / ry).powi(2)).sqrt();
                (d - 1.0).abs() * rx.min(ry) <= reach
            }
            _ => {
                let [x, y, w, h] = self.bounds();
                p[0] >= x - slop && p[0] <= x + w + slop && p[1] >= y - slop && p[1] <= y + h + slop
            }
        }
    }

    pub fn translate(&mut self, d: [f32; 2]) {
        for p in [&mut self.a, &mut self.b].into_iter().chain(self.points.iter_mut()) {
            p[0] += d[0];
            p[1] += d[1];
        }
    }

    /// Where the resize handles sit: both ends of a line, the four corners of a box, and none
    /// for marks that only move.
    pub fn handles(&self) -> Vec<[f32; 2]> {
        match self.tool {
            Tool::Arrow | Tool::Line => vec![self.a, self.b],
            t if t.is_box() => {
                let [x, y, w, h] = self.rect();
                vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]]
            }
            _ => Vec::new(),
        }
    }

    /// Take hold of handle `i` (an index into `handles`): returns which point now follows the
    /// pointer. A box is re-anchored so the opposite corner stays put.
    pub fn grab(&mut self, i: usize) -> Grab {
        if self.tool.is_box() {
            let corners = self.handles();
            self.a = corners[(i + 2) % 4];
            self.b = corners[i % 4];
            Grab::B
        } else if i == 0 {
            Grab::A
        } else {
            Grab::B
        }
    }

    pub fn set_point(&mut self, grab: Grab, p: [f32; 2]) {
        match grab {
            Grab::A => self.a = p,
            Grab::B => self.b = p,
        }
    }
}

/// The distance from `p` to the segment `a`–`b`.
pub fn segment_dist(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let (ab, ap) = ([b[0] - a[0], b[1] - a[1]], [p[0] - a[0], p[1] - a[1]]);
    let t = ((ap[0] * ab[0] + ap[1] * ab[1]) / (ab[0] * ab[0] + ab[1] * ab[1]).max(1e-6)).clamp(0.0, 1.0);
    dist(p, [a[0] + ab[0] * t, a[1] + ab[1] * t])
}

/// Shift held: lines snap to 45° steps, boxes become squares.
pub fn constrain(tool: Tool, a: [f32; 2], p: [f32; 2]) -> [f32; 2] {
    let (dx, dy) = (p[0] - a[0], p[1] - a[1]);
    if tool.is_box() {
        let side = dx.abs().max(dy.abs());
        [a[0] + side * dx.signum(), a[1] + side * dy.signum()]
    } else {
        let step = std::f32::consts::FRAC_PI_4;
        let angle = (dy.atan2(dx) / step).round() * step;
        let len = (dx * dx + dy * dy).sqrt();
        [a[0] + len * angle.cos(), a[1] + len * angle.sin()]
    }
}

/// `rect` (image points) as whole device pixels inside the image: `[x, y, w, h]`, or `None`
/// when nothing of it is on the image.
pub fn pixel_rect(shot: &Shot, rect: [f32; 4]) -> Option<[usize; 4]> {
    let x0 = (rect[0] * shot.scale).round().clamp(0.0, shot.width as f32) as usize;
    let y0 = (rect[1] * shot.scale).round().clamp(0.0, shot.height as f32) as usize;
    let x1 = ((rect[0] + rect[2]) * shot.scale).round().clamp(0.0, shot.width as f32) as usize;
    let y1 = ((rect[1] + rect[3]) * shot.scale).round().clamp(0.0, shot.height as f32) as usize;
    (x1 > x0 && y1 > y0).then_some([x0, y0, x1 - x0, y1 - y0])
}

/// Divides a window's sum by the window's width, `2r + 1`, rounding down as `/` does.
///
/// A blur divides once per channel per pixel per pass, 24 times a pixel in all, and a hardware
/// divide is the slowest thing in the loop; multiplying by a fixed-point reciprocal gives the
/// same answer for every sum a window up to 127 wide can hold (255 × 127), which covers a
/// 7 pt blur up to a 9× display. Wider windows divide.
#[derive(Clone, Copy)]
struct Mean {
    window: u32,
    reciprocal: u32,
}

impl Mean {
    const SHIFT: u32 = 22;

    fn over(r: usize) -> Mean {
        let window = (2 * r + 1) as u32;
        Mean { window, reciprocal: if window < 128 { (1 << Mean::SHIFT) / window + 1 } else { 0 } }
    }

    #[inline(always)]
    fn of(self, sum: u32) -> u8 {
        if self.reciprocal != 0 { ((sum * self.reciprocal) >> Mean::SHIFT) as u8 } else { (sum / self.window) as u8 }
    }
}

/// One box-blur pass along the rows of `w`-wide RGBA: each pixel becomes the mean of the
/// `2r + 1` around it, the window's ends clamped to the row's edge pixels.
fn blur_rows(src: &[u8], dst: &mut [u8], w: usize, r: usize) {
    let mean = Mean::over(r);
    for (row, out) in src.chunks_exact(w * 4).zip(dst.chunks_exact_mut(w * 4)) {
        let px = |i: usize| -> [u32; 4] {
            let p = &row[i.min(w - 1) * 4..][..4];
            [p[0] as u32, p[1] as u32, p[2] as u32, p[3] as u32]
        };
        let mut sum = [0u32; 4];
        for j in 0..=2 * r {
            let p = px(j.saturating_sub(r));
            sum = [sum[0] + p[0], sum[1] + p[1], sum[2] + p[2], sum[3] + p[3]];
        }
        for (i, o) in out.chunks_exact_mut(4).enumerate() {
            o.copy_from_slice(&[mean.of(sum[0]), mean.of(sum[1]), mean.of(sum[2]), mean.of(sum[3])]);
            let (leaving, entering) = (px(i.saturating_sub(r)), px(i + r + 1));
            for c in 0..4 {
                sum[c] = sum[c] + entering[c] - leaving[c];
            }
        }
    }
}

/// The same pass down the columns. It keeps one running sum per column and moves all of them
/// a row at a time, so memory is read and written in order, a row after a row, rather than
/// striding down each column in turn through an image far larger than the cache.
fn blur_columns(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize) {
    let mean = Mean::over(r);
    let stride = w * 4;
    let row = |y: usize| &src[y.min(h - 1) * stride..][..stride];
    let mut sums = vec![0u32; stride];
    for j in 0..=2 * r {
        for (sum, &v) in sums.iter_mut().zip(row(j.saturating_sub(r))) {
            *sum += v as u32;
        }
    }
    for (y, out) in dst.chunks_exact_mut(stride).enumerate() {
        for (o, &sum) in out.iter_mut().zip(&sums) {
            *o = mean.of(sum);
        }
        let (leaving, entering) = (row(y.saturating_sub(r)), row(y + r + 1));
        for ((sum, &e), &l) in sums.iter_mut().zip(entering).zip(leaving) {
            *sum = *sum + e as u32 - l as u32;
        }
    }
}

/// The pixels under `rect`, blurred: `([x, y, w, h] in device pixels, RGBA)`. Three box passes
/// each way approximate a Gaussian.
pub fn blurred(shot: &Shot, rect: [f32; 4]) -> Option<([usize; 4], Vec<u8>)> {
    let [x, y, w, h] = pixel_rect(shot, rect)?;
    let stride = shot.width as usize * 4;
    let mut a = Vec::with_capacity(w * h * 4);
    for row in y..y + h {
        a.extend_from_slice(&shot.rgba[row * stride + x * 4..row * stride + (x + w) * 4]);
    }
    let mut b = vec![0u8; a.len()];
    let r = ((BLUR_RADIUS * shot.scale).round() as usize).max(1);
    for _ in 0..3 {
        blur_rows(&a, &mut b, w, r);
        blur_columns(&b, &mut a, w, h, r);
    }
    Some(([x, y, w, h], a))
}

pub fn dist(a: [f32; 2], b: [f32; 2]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

pub fn rect_of(a: [f32; 2], b: [f32; 2]) -> [f32; 4] {
    [a[0].min(b[0]), a[1].min(b[1]), (a[0] - b[0]).abs(), (a[1] - b[1]).abs()]
}

/// An arrow from `a` to `b`: where the shaft ends (inside the head, so its round cap never
/// pokes through the tip) and the head's three corners.
pub fn arrow(a: [f32; 2], b: [f32; 2], width: f32) -> ([f32; 2], [[f32; 2]; 3]) {
    let len = dist(a, b).max(0.001);
    let (ux, uy) = ((b[0] - a[0]) / len, (b[1] - a[1]) / len);
    // The head grows with the stroke but never swallows a short arrow.
    let head = (width * 4.5 + 4.0).min(len * 0.6);
    let half = head * 0.42;
    let base = [b[0] - ux * head, b[1] - uy * head];
    let shaft_end = [b[0] - ux * head * 0.8, b[1] - uy * head * 0.8];
    (shaft_end, [b, [base[0] - uy * half, base[1] + ux * half], [base[0] + uy * half, base[1] - ux * half]])
}

/// A closed polyline around the ellipse inscribed in `[x, y, w, h]`.
pub fn ellipse([x, y, w, h]: [f32; 4], segments: usize) -> Vec<[f32; 2]> {
    let (cx, cy, rx, ry) = (x + w / 2.0, y + h / 2.0, w / 2.0, h / 2.0);
    (0..=segments)
        .map(|i| {
            let t = i as f32 / segments as f32 * std::f32::consts::TAU;
            [cx + rx * t.cos(), cy + ry * t.sin()]
        })
        .collect()
}

/// A closed polyline around a rectangle.
pub fn rect_outline([x, y, w, h]: [f32; 4]) -> Vec<[f32; 2]> {
    vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h], [x, y]]
}

/// A pixelation region snapped to whole cells and kept inside the image, as
/// `(x, y, columns, rows)` with `x`, `y` in image points.
pub fn pixel_grid(rect: [f32; 4], image: (f32, f32)) -> (f32, f32, u32, u32) {
    let x = rect[0].clamp(0.0, image.0);
    let y = rect[1].clamp(0.0, image.1);
    let w = (rect[0] + rect[2]).clamp(0.0, image.0) - x;
    let h = (rect[1] + rect[3]).clamp(0.0, image.1) - y;
    let (x, y) = (x.floor(), y.floor());
    // Round to the nearest whole cell, then drop any cell that would cross the image's edge.
    let fit = |from: f32, len: f32, limit: f32| {
        let mut n = (len / PIXEL_CELL).round().max(0.0) as u32;
        while n > 0 && from + n as f32 * PIXEL_CELL > limit + 0.01 {
            n -= 1;
        }
        n
    };
    (x, y, fit(x, w, image.0), fit(y, h, image.1))
}

/// The average colour of each pixelation cell: `columns * rows` RGBA values, row-major.
pub fn mosaic(shot: &Shot, rect: [f32; 4]) -> (f32, f32, u32, u32, Vec<u8>) {
    let (x, y, cols, rows) = pixel_grid(rect, shot.point_size());
    let cell = (PIXEL_CELL * shot.scale).max(1.0);
    let (px0, py0) = (x * shot.scale, y * shot.scale);
    let stride = shot.width as usize * 4;
    let mut out = Vec::with_capacity((cols * rows * 4) as usize);
    for row in 0..rows {
        let y0 = ((py0 + row as f32 * cell) as usize).min(shot.height as usize - 1);
        let y1 = ((py0 + (row + 1) as f32 * cell) as usize).clamp(y0 + 1, shot.height as usize);
        for col in 0..cols {
            let x0 = ((px0 + col as f32 * cell) as usize).min(shot.width as usize - 1);
            let x1 = ((px0 + (col + 1) as f32 * cell) as usize).clamp(x0 + 1, shot.width as usize);
            let mut acc = [0u64; 3];
            for yy in y0..y1 {
                for px in shot.rgba[yy * stride + x0 * 4..yy * stride + x1 * 4].chunks_exact(4) {
                    acc[0] += px[0] as u64;
                    acc[1] += px[1] as u64;
                    acc[2] += px[2] as u64;
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as u64;
            out.extend_from_slice(&[(acc[0] / n) as u8, (acc[1] / n) as u8, (acc[2] / n) as u8, 255]);
        }
    }
    (x, y, cols, rows, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The blur as it is defined, one pixel and one channel at a time with a plain divide: what
    /// the fast passes have to match exactly.
    fn box_pass_reference(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize, horizontal: bool) {
        let (lines, len) = if horizontal { (h, w) } else { (w, h) };
        let at = |line: usize, i: usize| if horizontal { (line * w + i) * 4 } else { (i * w + line) * 4 };
        let window = (2 * r + 1) as u32;
        for line in 0..lines {
            for c in 0..4 {
                for i in 0..len {
                    let sum: u32 = (0..=2 * r).map(|j| src[at(line, (i + j).saturating_sub(r).min(len - 1)) + c] as u32).sum();
                    dst[at(line, i) + c] = (sum / window) as u8;
                }
            }
        }
    }

    #[test]
    fn the_fast_blur_passes_match_the_definition_exactly() {
        // Noise, so every sum and every rounding is exercised; radii past the image's size and
        // past the reciprocal's range too.
        let (w, h) = (37usize, 23usize);
        let mut seed = 0x2545_F491u32;
        let src: Vec<u8> = (0..w * h * 4)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                (seed >> 11) as u8
            })
            .collect();
        for r in [1, 2, 7, 14, 21, 40, 63, 64, 90] {
            let (mut fast, mut slow) = (vec![0u8; src.len()], vec![0u8; src.len()]);
            blur_rows(&src, &mut fast, w, r);
            box_pass_reference(&src, &mut slow, w, h, r, true);
            assert_eq!(fast, slow, "rows, radius {r}");
            blur_columns(&src, &mut fast, w, h, r);
            box_pass_reference(&src, &mut slow, w, h, r, false);
            assert_eq!(fast, slow, "columns, radius {r}");
        }
        // The largest sum a window can hold divides exactly as well.
        for r in 1..=63 {
            let mean = Mean::over(r);
            for sum in [0, 1, mean.window - 1, mean.window, 255 * mean.window - 1, 255 * mean.window] {
                assert_eq!(mean.of(sum) as u32, sum / mean.window, "{sum} over {}", mean.window);
            }
        }
    }

    #[test]
    fn arrow_head_points_at_the_end() {
        let (shaft, [tip, l, r]) = arrow([0.0, 0.0], [100.0, 0.0], 4.0);
        assert_eq!(tip, [100.0, 0.0]);
        assert!(shaft[0] < 100.0 && shaft[0] > 70.0, "the shaft stops inside the head: {shaft:?}");
        assert!((l[0] - r[0]).abs() < 1e-4, "the base is perpendicular to the shaft");
        assert!((l[1] + r[1]).abs() < 1e-4, "and symmetric about it");
    }

    #[test]
    fn a_short_arrow_keeps_a_proportionate_head() {
        let (_, [tip, l, _]) = arrow([0.0, 0.0], [10.0, 0.0], 7.0);
        assert!(tip[0] - l[0] <= 6.0 + 1e-4, "the head is at most 60% of the length");
    }

    #[test]
    fn ellipse_is_closed_and_inscribed() {
        let pts = ellipse([10.0, 20.0, 100.0, 50.0], 32);
        assert_eq!(pts.len(), 33);
        assert!(dist(pts[0], pts[32]) < 1e-3);
        assert!(pts.iter().all(|p| p[0] >= 9.99 && p[0] <= 110.01 && p[1] >= 19.99 && p[1] <= 70.01));
    }

    #[test]
    fn stray_clicks_are_degenerate() {
        let mut a = Annotation::new(Tool::Rect, [5.0, 5.0], [0, 0, 0], 2.0);
        assert!(a.is_degenerate());
        a.b = [50.0, 40.0];
        assert!(!a.is_degenerate());
        assert_eq!(a.rect(), [5.0, 5.0, 45.0, 35.0]);
        assert!(!Annotation::new(Tool::Counter, [0.0, 0.0], [0, 0, 0], 2.0).is_degenerate(), "a counter is placed by a click");
        assert!(Annotation::new(Tool::Text, [0.0, 0.0], [0, 0, 0], 2.0).is_degenerate(), "empty text is nothing");
    }

    #[test]
    fn mosaic_averages_each_cell() {
        // 40×20 px at 2×: 20×10 pt, so two 10 pt cells side by side. Left half black, right white.
        let mut px = Vec::new();
        for _ in 0..20 {
            for x in 0..40 {
                let v = if x < 20 { 0 } else { 255 };
                px.extend_from_slice(&[v, v, v, 255]);
            }
        }
        let shot = Shot::new(40, 20, px, 2.0);
        let (x, y, cols, rows, cells) = mosaic(&shot, [0.0, 0.0, 20.0, 10.0]);
        assert_eq!((x, y, cols, rows), (0.0, 0.0, 2, 1));
        assert_eq!(cells, [0, 0, 0, 255, 255, 255, 255, 255]);
    }

    #[test]
    fn pixel_grid_stays_inside_the_image() {
        let (x, y, cols, rows) = pixel_grid([-20.0, 5.0, 60.0, 500.0], (100.0, 50.0));
        assert_eq!((x, y), (0.0, 5.0));
        assert_eq!((cols, rows), (4, 4), "40 pt wide; 45 pt tall rounds to 5 cells, but only 4 fit");
    }

    fn boxed(tool: Tool, a: [f32; 2], b: [f32; 2]) -> Annotation {
        let mut ann = Annotation::new(tool, a, [0, 0, 0], 4.0);
        ann.b = b;
        ann
    }

    #[test]
    fn outlines_are_hit_on_the_stroke_and_fills_anywhere_inside() {
        let mut r = boxed(Tool::Rect, [10.0, 10.0], [110.0, 90.0]);
        assert!(r.hit([10.0, 50.0], 3.0), "on the left edge");
        assert!(!r.hit([60.0, 50.0], 3.0), "the middle of an outline is empty");
        r.filled = true;
        assert!(r.hit([60.0, 50.0], 3.0));
        let e = boxed(Tool::Ellipse, [0.0, 0.0], [100.0, 60.0]);
        assert!(e.hit([100.0, 30.0], 3.0), "the ellipse's rightmost point");
        assert!(!e.hit([50.0, 30.0], 3.0), "its centre");
        assert!(!e.hit([2.0, 2.0], 3.0), "the corner of its box is outside the curve");
        let l = boxed(Tool::Line, [0.0, 0.0], [100.0, 100.0]);
        assert!(l.hit([50.0, 52.0], 3.0) && !l.hit([50.0, 70.0], 3.0));
    }

    #[test]
    fn translate_moves_every_point() {
        let mut pen = Annotation::new(Tool::Pen, [1.0, 1.0], [0, 0, 0], 2.0);
        pen.points.push([5.0, 9.0]);
        pen.translate([10.0, -1.0]);
        assert_eq!(pen.points, [[11.0, 0.0], [15.0, 8.0]]);
        assert_eq!(pen.bounds(), [11.0, 0.0, 4.0, 8.0]);
    }

    #[test]
    fn grabbing_a_corner_pins_the_opposite_one() {
        let mut r = boxed(Tool::Rect, [10.0, 10.0], [110.0, 90.0]);
        assert_eq!(r.handles().len(), 4);
        let grab = r.grab(0); // top-left
        r.set_point(grab, [30.0, 40.0]);
        assert_eq!(r.rect(), [30.0, 40.0, 80.0, 50.0], "the bottom-right corner stayed at (110, 90)");
        let mut arrow = boxed(Tool::Arrow, [0.0, 0.0], [50.0, 0.0]);
        let tail = arrow.grab(0);
        arrow.set_point(tail, [0.0, 20.0]);
        assert_eq!((arrow.a, arrow.b), ([0.0, 20.0], [50.0, 0.0]), "an arrow keeps its direction");
        assert!(Annotation::new(Tool::Counter, [0.0, 0.0], [0, 0, 0], 2.0).handles().is_empty());
    }

    #[test]
    fn shift_constrains_lines_to_45_degrees_and_boxes_to_squares() {
        let p = constrain(Tool::Line, [0.0, 0.0], [100.0, 8.0]);
        assert!(p[1].abs() < 1e-3 && (p[0] - 100.32).abs() < 0.1, "nearly horizontal snaps flat: {p:?}");
        let d = constrain(Tool::Arrow, [0.0, 0.0], [50.0, 60.0]);
        assert!((d[0] - d[1]).abs() < 1e-3, "nearly diagonal snaps to 45°: {d:?}");
        assert_eq!(constrain(Tool::Rect, [10.0, 10.0], [70.0, 40.0]), [70.0, 70.0]);
        assert_eq!(constrain(Tool::Ellipse, [10.0, 10.0], [-20.0, 0.0]), [-20.0, -20.0], "the drag's direction is kept");
    }

    #[test]
    fn blur_smooths_an_edge_and_keeps_flat_areas_flat() {
        // Left half black, right half white.
        let mut px = Vec::new();
        for _ in 0..40 {
            for x in 0..80 {
                let v = if x < 40 { 0 } else { 255 };
                px.extend_from_slice(&[v, v, v, 255]);
            }
        }
        let shot = Shot::new(80, 40, px, 1.0);
        let ([x, y, w, h], out) = blurred(&shot, [0.0, 0.0, 80.0, 40.0]).unwrap();
        assert_eq!([x, y, w, h], [0, 0, 80, 40]);
        let at = |px: usize| out[(20 * 80 + px) * 4];
        assert!(at(0) < 5 && at(79) > 250, "far from the edge nothing changes");
        assert!(at(40) > 60 && at(40) < 200, "the edge is now a ramp: {}", at(40));
        assert!(at(34) < at(40) && at(40) < at(46), "that rises across it");
        assert!(out.chunks_exact(4).all(|p| p[3] == 255), "opaque stays opaque");
        assert!(blurred(&shot, [200.0, 0.0, 10.0, 10.0]).is_none(), "off the image there is nothing to blur");
    }

    #[test]
    fn pixel_rect_clamps_to_the_image() {
        let shot = Shot::new(100, 50, vec![0; 100 * 50 * 4], 2.0);
        assert_eq!(pixel_rect(&shot, [10.0, 5.0, 20.0, 10.0]), Some([20, 10, 40, 20]));
        assert_eq!(pixel_rect(&shot, [40.0, 20.0, 100.0, 100.0]), Some([80, 40, 20, 10]));
    }

    #[test]
    fn tools_have_distinct_keys() {
        let mut keys: Vec<char> = Tool::ALL.iter().map(|t| t.key()).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), Tool::ALL.len());
        assert_eq!(Tool::for_key('A'), Some(Tool::Arrow));
        assert_eq!(Tool::for_key('z'), None);
    }
}
