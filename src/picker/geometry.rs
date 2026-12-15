use rune::Cursor;

use crate::platform::screen::WindowInfo;

const HANDLE_REACH: f32 = 10.0;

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

pub fn handle_at([x, y, w, h]: [f32; 4], [px, py]: [f32; 2]) -> Option<Edges> {
    let near = |a: f32, b: f32| (a - b).abs() <= HANDLE_REACH;
    let (on_x, on_y) = (
        px >= x - HANDLE_REACH && px <= x + w + HANDLE_REACH,
        py >= y - HANDLE_REACH && py <= y + h + HANDLE_REACH,
    );
    let edges = Edges {
        left: near(px, x) && on_y,
        right: near(px, x + w) && on_y,
        top: near(py, y) && on_x,
        bottom: near(py, y + h) && on_x,
    };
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
    [
        x0.min(x1).round(),
        y0.min(y1).round(),
        (x1 - x0).abs().round(),
        (y1 - y0).abs().round(),
    ]
}

pub(super) fn moved([x, y, w, h]: [f32; 4], d: [f32; 2], bounds: (f32, f32)) -> [f32; 4] {
    [
        (x + d[0]).clamp(0.0, (bounds.0 - w).max(0.0)).round(),
        (y + d[1]).clamp(0.0, (bounds.1 - h).max(0.0)).round(),
        w,
        h,
    ]
}

pub fn windows_on(windows: &[WindowInfo], display: [f64; 4]) -> Vec<(u32, [f32; 4])> {
    windows
        .iter()
        .filter_map(|w| {
            let x0 = w.bounds[0].max(display[0]);
            let y0 = w.bounds[1].max(display[1]);
            let x1 = (w.bounds[0] + w.bounds[2]).min(display[0] + display[2]);
            let y1 = (w.bounds[1] + w.bounds[3]).min(display[1] + display[3]);
            (x1 - x0 >= 1.0 && y1 - y0 >= 1.0).then(|| {
                (
                    w.id,
                    [
                        (x0 - display[0]) as f32,
                        (y0 - display[1]) as f32,
                        (x1 - x0) as f32,
                        (y1 - y0) as f32,
                    ],
                )
            })
        })
        .collect()
}

pub(super) fn window_under(windows: &[(u32, [f32; 4])], x: f32, y: f32) -> Option<usize> {
    windows
        .iter()
        .position(|(_, r)| x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3])
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Lock {
    #[default]
    Free,
    Ratio(f32, f32),
    Size(f32, f32),
}

impl Lock {
    pub const RATIOS: [Lock; 4] = [
        Lock::Ratio(1.0, 1.0),
        Lock::Ratio(4.0, 3.0),
        Lock::Ratio(3.0, 2.0),
        Lock::Ratio(16.0, 9.0),
    ];

    pub fn id(self) -> String {
        match self {
            Lock::Free => "free".into(),
            Lock::Ratio(w, h) => format!("{w}:{h}"),
            Lock::Size(w, h) => format!("{w}x{h}"),
        }
    }

    pub fn parse(id: &str) -> Lock {
        let pair = |sep: char| {
            let (a, b) = id.split_once(sep)?;
            let (a, b) = (a.trim().parse::<f32>().ok()?, b.trim().parse::<f32>().ok()?);
            (a.is_finite() && b.is_finite() && a >= 1.0 && b >= 1.0).then_some((a, b))
        };
        if let Some((w, h)) = pair(':') {
            Lock::Ratio(w, h)
        } else if let Some((w, h)) = pair('x') {
            Lock::Size(w, h)
        } else {
            Lock::Free
        }
    }

    pub fn label(self) -> String {
        match self {
            Lock::Free => "Free".into(),
            Lock::Ratio(w, h) => format!("{w}:{h}"),
            Lock::Size(w, h) => format!("{w} × {h}"),
        }
    }

    pub fn fit(self, [x, y, w, h]: [f32; 4], bounds: (f32, f32)) -> [f32; 4] {
        match self {
            Lock::Free => [x, y, w, h],
            Lock::Ratio(rw, rh) => {
                let r = rw / rh;
                let w = w.min(bounds.0 - x).min((bounds.1 - y) * r).max(1.0);
                [x, y, w.round(), (w / r).round()]
            }
            Lock::Size(lw, lh) => {
                let (w, h) = (lw.min(bounds.0), lh.min(bounds.1));
                moved([x, y, w, h], [0.0, 0.0], bounds)
            }
        }
    }
}

pub fn locked_rect(start: (f32, f32), now: (f32, f32), bounds: (f32, f32), lock: Lock) -> [f32; 4] {
    let (dx, dy) = (now.0 - start.0, now.1 - start.1);
    let (sx, sy) = (if dx < 0.0 { -1.0 } else { 1.0 }, if dy < 0.0 { -1.0 } else { 1.0 });
    let (w, h) = match lock {
        Lock::Free => return drag_rect(start, now, bounds, false, false),
        Lock::Size(w, h) => (w.min(bounds.0), h.min(bounds.1)),
        Lock::Ratio(rw, rh) => {
            let r = rw / rh;
            let room_x = if sx > 0.0 { bounds.0 - start.0 } else { start.0 };
            let room_y = if sy > 0.0 { bounds.1 - start.1 } else { start.1 };
            let w = dx.abs().max(dy.abs() * r).min(room_x).min(room_y * r);
            (w, w / r)
        }
    };
    let x = if sx > 0.0 { start.0 } else { start.0 - w };
    let y = if sy > 0.0 { start.1 } else { start.1 - h };
    let [x, y, ..] = moved([x, y, w, h], [0.0, 0.0], bounds);
    [x, y, w.round(), h.round()]
}

pub fn resized_locked(from: [f32; 4], edges: Edges, p: [f32; 2], bounds: (f32, f32), lock: Lock) -> [f32; 4] {
    let rect = resized(from, edges, p, bounds);
    let Lock::Ratio(rw, rh) = lock else { return rect };
    let r = rw / rh;
    let [x, y, w, h] = rect;
    if edges.left || edges.right {
        let h = (w / r).round();
        let y = if edges.top { from[1] + from[3] - h } else { y };
        [x, y.max(0.0), w, h.min(bounds.1 - y.max(0.0))]
    } else {
        let w = (h * r).round();
        [x, y, w.min(bounds.0 - x), h]
    }
}

pub fn drag_rect(start: (f32, f32), now: (f32, f32), bounds: (f32, f32), square: bool, centred: bool) -> [f32; 4] {
    let (mut dx, mut dy) = (now.0 - start.0, now.1 - start.1);
    if square {
        let side = dx.abs().max(dy.abs());
        (dx, dy) = (
            side * if dx < 0.0 { -1.0 } else { 1.0 },
            side * if dy < 0.0 { -1.0 } else { 1.0 },
        );
    }
    let (a, b) = if centred {
        ((start.0 - dx, start.1 - dy), (start.0 + dx, start.1 + dy))
    } else {
        (start, (start.0 + dx, start.1 + dy))
    };
    let clamp = |(x, y): (f32, f32)| (x.clamp(0.0, bounds.0), y.clamp(0.0, bounds.1));
    let (a, b) = (clamp(a), clamp(b));
    [
        a.0.min(b.0).round(),
        a.1.min(b.1).round(),
        (a.0 - b.0).abs().round(),
        (a.1 - b.1).abs().round(),
    ]
}
