mod geometry;
pub mod precision;
pub mod ruler;
pub mod snap;
#[cfg(test)]
mod tests;
mod view;

pub use geometry::{Edges, Lock, drag_rect, handle_at, locked_rect, windows_on};
pub use view::view;

use std::sync::Arc;

use rune::{Cursor, Key, KeyEvent, Phase, Tx};

use crate::capture::Mode;
use crate::hub;
use crate::picker::snap::{EdgeMap, Snapped, Snapper, along_edge};

use geometry::{inside, moved, resized_locked, window_under};

const MIN_SIDE: f32 = 4.0;
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Gesture {
    #[default]
    None,
    Draw,
    Resize {
        edges: Edges,
        from: [f32; 4],
    },
    Move {
        from: [f32; 4],
        grab: [f32; 2],
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Scrolling {
    pub height: f32,
    pub lost: bool,
    pub auto: bool,
}

pub struct Picker {
    pub display: [f64; 4],
    pub mode: Mode,
    pub sel: Option<[f32; 4]>,
    pub dragging: bool,
    pub pointer: Option<[f32; 2]>,
    pub windows: Vec<(u32, [f32; 4])>,
    pub over: Option<usize>,
    pub snap: bool,
    pub edges: Option<Arc<EdgeMap>>,
    pub session: u64,
    pub anchor: Option<[f32; 2]>,
    pub anchor_snapped: Snapped,
    pub point_snapped: Snapped,
    pub constrained: bool,
    pub adjust: bool,
    pub adjusting: bool,
    pub gesture: Gesture,
    pub lit: [bool; 4],
    pub hover: Option<[f32; 2]>,
    pub padding: f32,
    pub pick_mode: Mode,
    pub scroll: Option<Scrolling>,
    pub magnifier: bool,
    pub crosshair: bool,
    pub still: Option<precision::Still>,
    pub lock: Lock,
    pub countdown: Option<u32>,
    pub ruler: Option<ruler::Ruler>,
}

impl Picker {
    pub fn new(display: [f64; 4]) -> Picker {
        Picker {
            display,
            mode: Mode::Area,
            sel: None,
            dragging: false,
            pointer: None,
            windows: Vec::new(),
            over: None,
            snap: true,
            edges: None,
            session: 0,
            anchor: None,
            anchor_snapped: Snapped::default(),
            point_snapped: Snapped::default(),
            constrained: false,
            adjust: true,
            adjusting: false,
            gesture: Gesture::None,
            lit: [false; 4],
            hover: None,
            padding: 0.0,
            pick_mode: Mode::Area,
            scroll: None,
            magnifier: false,
            crosshair: false,
            still: None,
            lock: Lock::Free,
            countdown: None,
            ruler: None,
        }
    }

    pub fn begin(&mut self, mode: Mode, windows: Vec<(u32, [f32; 4])>) {
        self.mode = mode;
        if mode != Mode::Window {
            self.pick_mode = mode;
        }
        self.windows = windows;
        self.over = None;
        self.sel = None;
        self.dragging = false;
        self.pointer = None;
        self.edges = None;
        self.anchor = None;
        self.anchor_snapped = Snapped::default();
        self.point_snapped = Snapped::default();
        self.adjusting = false;
        self.gesture = Gesture::None;
        self.lit = [false; 4];
        self.hover = None;
        self.scroll = None;
        self.still = None;
        self.countdown = None;
        self.ruler = None;
    }

    pub fn reset(&mut self) {
        let mode = self.mode;
        self.begin(mode, Vec::new());
    }

    pub fn clear(&mut self) {
        self.sel = None;
        self.adjusting = false;
        self.gesture = Gesture::None;
        self.dragging = false;
        self.lit = [false; 4];
    }

    pub fn padded(&self, [x, y, w, h]: [f32; 4]) -> [f32; 4] {
        let (bw, bh) = self.size();
        let p = self.padding.max(0.0);
        let (x0, y0) = ((x - p).max(0.0), (y - p).max(0.0));
        let (x1, y1) = ((x + w + p).min(bw), (y + h + p).min(bh));
        [x0, y0, x1 - x0, y1 - y0]
    }

    pub fn set_lock(&mut self, lock: Lock) {
        self.lock = lock;
        if let Some(rect) = self.sel {
            self.sel = Some(lock.fit(rect, self.size()));
            self.selection_changed();
        }
    }

    pub fn stamp_ruler(&mut self) {
        if let Some(r) = self.ruler.filter(|r| r.done) {
            let area = r.stamp_area(self.size());
            hub::stamp_ruler(self.global(area), r.within(area), r.label());
        }
    }

    pub fn confirm(&mut self) {
        if self.mode == Mode::Ruler {
            self.stamp_ruler();
        } else if self.scroll.is_some() {
            hub::finish_scroll();
        } else if let (true, Some(rect)) = (self.adjusting, self.sel) {
            let area = self.global(self.padded(rect));
            if self.mode == Mode::Scrolling {
                self.adjusting = false;
                self.gesture = Gesture::None;
                self.lit = [false; 4];
                self.scroll = Some(Scrolling::default());
                hub::begin_scroll(area, self.display);
            } else {
                hub::finish_pick(area, self.mode);
            }
        }
    }

    pub fn nudge(&mut self, d: [f32; 2]) {
        if let (true, Some(rect)) = (self.adjusting, self.sel) {
            self.sel = Some(moved(rect, d, self.size()));
            self.lit = [false; 4];
            self.selection_changed();
        }
    }

    pub fn selection_changed(&self) {
        if let Some(rect) = self.sel {
            crate::capture::watch::selection(self.global(self.padded(rect)));
        }
    }

    fn cursor(&self) -> Cursor {
        if self.mode == Mode::Window {
            return Cursor::Default;
        }
        match self.gesture {
            Gesture::Resize { edges, .. } => return edges.cursor(),
            Gesture::Move { .. } => return Cursor::Grabbing,
            Gesture::Draw => return Cursor::Crosshair,
            Gesture::None => {}
        }
        match (self.adjusting, self.sel, self.hover) {
            (true, Some(rect), Some(p)) => match handle_at(rect, p) {
                Some(edges) => edges.cursor(),
                None if inside(rect, p) => Cursor::Grab,
                None => Cursor::Crosshair,
            },
            _ => Cursor::Crosshair,
        }
    }

    fn snap_move(&self, rect: [f32; 4], d: [f32; 2], free: bool) -> ([f32; 4], [bool; 4]) {
        let bounds = self.size();
        let [x, y, w, h] = moved(rect, d, bounds);
        let (mid_x, mid_y) = (x + w / 2.0, y + h / 2.0);
        let best = |a: Option<f32>, b: Option<f32>| match (a, b) {
            (Some(a), Some(b)) => Some(if a.abs() <= b.abs() { (a, 0) } else { (b, 1) }),
            (Some(a), None) => Some((a, 0)),
            (None, Some(b)) => Some((b, 1)),
            (None, None) => None,
        };
        let shift = |p: [f32; 2], horizontal: bool| {
            let (q, snapped) = self.snap_point(p, free);
            if horizontal {
                snapped.x.then(|| q[0] - p[0])
            } else {
                snapped.y.then(|| q[1] - p[1])
            }
        };
        let mut lit = [false; 4];
        let mut out = [x, y, w, h];
        if let Some((dx, which)) = best(shift([x, mid_y], true), shift([x + w, mid_y], true)) {
            out[0] += dx;
            lit[which] = true;
        }
        if let Some((dy, which)) = best(shift([mid_x, y], false), shift([mid_x, y + h], false)) {
            out[1] += dy;
            lit[2 + which] = true;
        }
        (moved(out, [0.0, 0.0], bounds), lit)
    }

    pub fn snap_point(&self, p: [f32; 2], free: bool) -> ([f32; 2], Snapped) {
        self.snap_along(p, &[p[1]], &[p[0]], free)
    }

    fn snap_along(&self, p: [f32; 2], ys: &[f32], xs: &[f32], free: bool) -> ([f32; 2], Snapped) {
        if !self.snap || free || self.mode == Mode::Window {
            return (p, Snapped::default());
        }
        let rects: Vec<[f32; 4]> = self.windows.iter().map(|(_, r)| *r).collect();
        Snapper {
            display: self.size(),
            windows: &rects,
            edges: self.edges.as_deref(),
        }
        .snap_along(p, ys, xs)
    }

    fn snap_corner(&self, p: [f32; 2], far: [f32; 2], free: bool) -> ([f32; 2], Snapped) {
        self.snap_along(p, &along_edge(p[1], far[1]), &along_edge(p[0], far[0]), free)
    }

    fn snap_resize(&self, p: [f32; 2], edges: Edges, from: [f32; 4], free: bool) -> ([f32; 2], Snapped) {
        let side = |at: f32, near: bool, far: bool, lo: f32, len: f32| match (near, far) {
            (true, _) => along_edge(at, lo + len),
            (_, true) => along_edge(at, lo),
            _ => [at, lo + len / 2.0, lo + len / 2.0],
        };
        let ys = side(p[1], edges.top, edges.bottom, from[1], from[3]);
        let xs = side(p[0], edges.left, edges.right, from[0], from[2]);
        self.snap_along(p, &ys, &xs, free)
    }

    pub fn toggle_window_mode(&mut self) {
        self.mode = match self.mode {
            Mode::Area | Mode::Region => Mode::Window,
            Mode::Window => self.pick_mode,
            other => other,
        };
        self.sel = None;
        self.over = match (self.mode, self.pointer) {
            (Mode::Window, Some([x, y])) => window_under(&self.windows, x, y),
            _ => None,
        };
    }

    fn size(&self) -> (f32, f32) {
        (self.display[2] as f32, self.display[3] as f32)
    }

    fn global(&self, [x, y, w, h]: [f32; 4]) -> [f64; 4] {
        [
            self.display[0] + x as f64,
            self.display[1] + y as f64,
            w as f64,
            h as f64,
        ]
    }
}

fn snapped_edges(s: &Picker) -> [bool; 4] {
    let (Some(anchor), Some(point)) = (s.anchor, s.pointer) else {
        return [false; 4];
    };
    if s.constrained {
        return [false; 4];
    }
    let (a, p) = (s.anchor_snapped, s.point_snapped);
    let (left, right) = if anchor[0] <= point[0] { (a.x, p.x) } else { (p.x, a.x) };
    let (top, bottom) = if anchor[1] <= point[1] { (a.y, p.y) } else { (p.y, a.y) };
    [left, right, top, bottom]
}

pub fn on_key(s: &mut Picker, ev: &KeyEvent, _: &mut Tx) -> bool {
    if s.countdown.is_some() {
        if ev.key == Key::Escape {
            hub::cancel_pick();
        }
        return ev.key == Key::Escape;
    }
    let step = if ev.mods.shift { 10.0 } else { 1.0 };
    match &ev.key {
        Key::Escape => hub::cancel_pick(),
        Key::Enter => hub::confirm_pick(),
        Key::Left => hub::nudge_pick([-step, 0.0]),
        Key::Right => hub::nudge_pick([step, 0.0]),
        Key::Up => hub::nudge_pick([0.0, -step]),
        Key::Down => hub::nudge_pick([0.0, step]),
        Key::Text(t) if t == " " => hub::toggle_window_mode(),
        _ => return false,
    }
    true
}

fn begin_gesture(s: &mut Picker, raw: [f32; 2], clicks: u32, free: bool) {
    if let (true, Some(rect)) = (s.adjusting, s.sel) {
        if clicks >= 2 && inside(rect, raw) {
            s.confirm();
            return;
        }
        if let Some(edges) = handle_at(rect, raw) {
            s.gesture = match s.lock {
                Lock::Size(..) => Gesture::Move { from: rect, grab: raw },
                _ => Gesture::Resize { edges, from: rect },
            };
            return;
        }
        if inside(rect, raw) {
            s.gesture = Gesture::Move { from: rect, grab: raw };
            return;
        }
    }
    hub::picker_started(s.display);
    s.adjusting = false;
    s.sel = None;
    s.lit = [false; 4];
    s.gesture = Gesture::Draw;
    let (anchor, snapped) = s.snap_point(raw, free);
    (s.anchor, s.anchor_snapped) = (Some(anchor), snapped);
}

fn on_drag(s: &mut Picker, d: &mut rune::Drag, tx: &mut Tx) {
    drag(s, d, tx);
    s.selection_changed();
}

fn measure(s: &mut Picker, d: &rune::Drag, raw: [f32; 2], free: bool) {
    let (p, _) = s.snap_point(
        if d.phase == Phase::Down {
            [d.start_x, d.start_y]
        } else {
            raw
        },
        free,
    );
    let p = [p[0].round(), p[1].round()];
    s.pointer = Some(p);
    s.hover = Some(raw);
    if d.phase == Phase::Down {
        hub::picker_started(s.display);
        s.ruler = Some(ruler::Ruler::new(p));
        s.dragging = true;
        return;
    }
    let Some(r) = s.ruler.as_mut().filter(|r| !r.done) else {
        return;
    };
    r.reach(p);
    if d.phase == Phase::Up {
        s.dragging = false;
        if d.cancelled() || r.length() < 1.0 {
            s.ruler = None;
        } else {
            r.done = true;
        }
    }
}

fn drag(s: &mut Picker, d: &mut rune::Drag, tx: &mut Tx) {
    tx.instant();
    let bounds = s.size();
    if s.mode == Mode::Window {
        if d.phase == Phase::Up
            && !d.cancelled()
            && let Some((id, _)) = window_under(&s.windows, d.x, d.y).and_then(|i| s.windows.get(i))
        {
            hub::finish_window(*id);
        }
        return;
    }
    let mods = tx.mods();
    let raw = [d.x, d.y];
    if s.mode == Mode::Ruler {
        return measure(s, d, raw, mods.cmd);
    }
    if d.phase == Phase::Down {
        begin_gesture(s, [d.start_x, d.start_y], d.clicks, mods.cmd);
        s.dragging = s.gesture != Gesture::None;
        return;
    }
    let (point, snapped) = match (s.gesture, s.anchor) {
        (Gesture::Draw, Some(anchor)) => s.snap_corner(raw, anchor, mods.cmd),
        (Gesture::Resize { edges, from }, _) => s.snap_resize(raw, edges, from, mods.cmd),
        _ => s.snap_point(raw, mods.cmd),
    };
    s.pointer = Some([
        point[0].clamp(0.0, bounds.0).round(),
        point[1].clamp(0.0, bounds.1).round(),
    ]);
    s.hover = Some(raw);
    match s.gesture {
        Gesture::None => {}
        Gesture::Draw => {
            let anchor = s.anchor.unwrap_or([d.start_x, d.start_y]);
            s.point_snapped = snapped;
            s.constrained = mods.shift || mods.alt || s.lock != Lock::Free;
            let rect = if s.lock == Lock::Free {
                drag_rect(
                    (anchor[0], anchor[1]),
                    (point[0], point[1]),
                    bounds,
                    mods.shift,
                    mods.alt,
                )
            } else {
                locked_rect((anchor[0], anchor[1]), (point[0], point[1]), bounds, s.lock)
            };
            s.lit = snapped_edges(s);
            match d.phase {
                Phase::Up => {
                    s.gesture = Gesture::None;
                    s.dragging = false;
                    if s.mode == Mode::Colour && !d.cancelled() {
                        let spot = [anchor[0].floor(), anchor[1].floor(), 1.0, 1.0];
                        let area = if rect[2] < MIN_SIDE || rect[3] < MIN_SIDE {
                            spot
                        } else {
                            rect
                        };
                        s.clear();
                        hub::finish_pick(s.global(area), s.mode);
                    } else if d.cancelled() || rect[2] < MIN_SIDE || rect[3] < MIN_SIDE {
                        s.clear();
                    } else if s.adjust {
                        s.sel = Some(rect);
                        s.adjusting = true;
                    } else {
                        s.clear();
                        hub::finish_pick(s.global(s.padded(rect)), s.mode);
                    }
                }
                _ => s.sel = Some(rect),
            }
        }
        Gesture::Resize { edges, from } => {
            let rect = resized_locked(from, edges, point, bounds, s.lock);
            s.lit = [
                edges.left && snapped.x,
                edges.right && snapped.x,
                edges.top && snapped.y,
                edges.bottom && snapped.y,
            ];
            s.sel = Some(if d.cancelled() { from } else { rect });
            if d.phase == Phase::Up {
                s.gesture = Gesture::None;
                s.dragging = false;
                if rect[2] < MIN_SIDE || rect[3] < MIN_SIDE {
                    s.sel = Some(from);
                }
            }
        }
        Gesture::Move { from, grab } => {
            let (rect, lit) = s.snap_move(from, [raw[0] - grab[0], raw[1] - grab[1]], mods.cmd);
            s.sel = Some(if d.cancelled() { from } else { rect });
            s.lit = lit;
            if d.phase == Phase::Up {
                s.gesture = Gesture::None;
                s.dragging = false;
            }
        }
    }
}
