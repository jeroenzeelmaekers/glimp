//! The selection's geometry: the rectangle a drag makes, its edge and corner handles, and
//! moving and resizing it inside the display. Plain arithmetic on rectangles, in the display's points.

use rune::Cursor;

use crate::platform::screen::WindowInfo;

/// How close, in points, a press must be to a corner or an edge to take hold of it: a 20 pt
/// target across the edge, the smallest the HIG allows.
const HANDLE_REACH: f32 = 10.0;

/// Which edges of the selection a gesture moves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Edges {
    pub left: bool,
    pub right: bool,
    pub top: bool,
    pub bottom: bool,
}

impl Edges {
    pub(super) fn cursor(self) -> Cursor {
        match (self.left, self.right, self.top, self.bottom) {
            (true, _, true, _) | (_, true, _, true) => Cursor::ResizeNwse,
            (true, _, _, true) | (_, true, true, _) => Cursor::ResizeNesw,
            (true, _, _, _) | (_, true, _, _) => Cursor::ResizeEw,
            _ => Cursor::ResizeNs,
        }
    }
}

/// The handle of `rect` at `p`, if any: a corner first, then an edge.
pub fn handle_at([x, y, w, h]: [f32; 4], [px, py]: [f32; 2]) -> Option<Edges> {
    let near = |a: f32, b: f32| (a - b).abs() <= HANDLE_REACH;
    let (on_x, on_y) = (px >= x - HANDLE_REACH && px <= x + w + HANDLE_REACH, py >= y - HANDLE_REACH && py <= y + h + HANDLE_REACH);
    let edges = Edges { left: near(px, x) && on_y, right: near(px, x + w) && on_y, top: near(py, y) && on_x, bottom: near(py, y + h) && on_x };
    // A small selection has both of an axis's edges in reach: take the nearer.
    let edges = Edges {
        left: edges.left && (!edges.right || (px - x).abs() <= (px - x - w).abs()),
        right: edges.right && (!edges.left || (px - x - w).abs() < (px - x).abs()),
        top: edges.top && (!edges.bottom || (py - y).abs() <= (py - y - h).abs()),
        bottom: edges.bottom && (!edges.top || (py - y - h).abs() < (py - y).abs()),
    };
    (edges != Edges::default()).then_some(edges)
}

pub(super) fn inside([x, y, w, h]: [f32; 4], [px, py]: [f32; 2]) -> bool {
    px > x && px < x + w && py > y && py < y + h
}

/// `from` with the chosen `edges` moved to `p`, kept the right way round and on the display.
pub fn resized(from: [f32; 4], edges: Edges, p: [f32; 2], bounds: (f32, f32)) -> [f32; 4] {
    let (mut x0, mut y0, mut x1, mut y1) = (from[0], from[1], from[0] + from[2], from[1] + from[3]);
    let (px, py) = (p[0].clamp(0.0, bounds.0), p[1].clamp(0.0, bounds.1));
    if edges.left {
        x0 = px;
    }
    if edges.right {
        x1 = px;
    }
    if edges.top {
        y0 = py;
    }
    if edges.bottom {
        y1 = py;
    }
    [x0.min(x1).round(), y0.min(y1).round(), (x1 - x0).abs().round(), (y1 - y0).abs().round()]
}

/// `rect` moved by `d`, kept whole on the display.
pub(super) fn moved([x, y, w, h]: [f32; 4], d: [f32; 2], bounds: (f32, f32)) -> [f32; 4] {
    [(x + d[0]).clamp(0.0, (bounds.0 - w).max(0.0)).round(), (y + d[1]).clamp(0.0, (bounds.1 - h).max(0.0)).round(), w, h]
}

/// The parts of `windows` that are on `display`, in the display's own points.
pub fn windows_on(windows: &[WindowInfo], display: [f64; 4]) -> Vec<(u32, [f32; 4])> {
    windows
        .iter()
        .filter_map(|w| {
            let x0 = w.bounds[0].max(display[0]);
            let y0 = w.bounds[1].max(display[1]);
            let x1 = (w.bounds[0] + w.bounds[2]).min(display[0] + display[2]);
            let y1 = (w.bounds[1] + w.bounds[3]).min(display[1] + display[3]);
            (x1 - x0 >= 1.0 && y1 - y0 >= 1.0).then(|| (w.id, [(x0 - display[0]) as f32, (y0 - display[1]) as f32, (x1 - x0) as f32, (y1 - y0) as f32]))
        })
        .collect()
}

/// The front-most window containing the point.
pub(super) fn window_under(windows: &[(u32, [f32; 4])], x: f32, y: f32) -> Option<usize> {
    windows.iter().position(|(_, r)| x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3])
}

/// The rectangle a drag from `start` to `now` selects, kept on the display. `square` (Shift)
/// makes it as tall as it is wide; `centred` (Option) grows it from `start` in every direction.
pub fn drag_rect(start: (f32, f32), now: (f32, f32), bounds: (f32, f32), square: bool, centred: bool) -> [f32; 4] {
    let (mut dx, mut dy) = (now.0 - start.0, now.1 - start.1);
    if square {
        let side = dx.abs().max(dy.abs());
        (dx, dy) = (side * if dx < 0.0 { -1.0 } else { 1.0 }, side * if dy < 0.0 { -1.0 } else { 1.0 });
    }
    let (a, b) = if centred { ((start.0 - dx, start.1 - dy), (start.0 + dx, start.1 + dy)) } else { (start, (start.0 + dx, start.1 + dy)) };
    let clamp = |(x, y): (f32, f32)| (x.clamp(0.0, bounds.0), y.clamp(0.0, bounds.1));
    let (a, b) = (clamp(a), clamp(b));
    [a.0.min(b.0).round(), a.1.min(b.1).round(), (a.0 - b.0).abs().round(), (a.1 - b.1).abs().round()]
}
