//! The area and window picker: one full-display overlay per display. The screen stays as it
//! is until a drag begins. The pointer is the system's Cross pointer, which the HIG reserves
//! for precise rectangular selection, with its coordinates beside it; while dragging,
//! everything outside the selection dims and its size is shown at the pointer.
//! Shift makes the selection square, Option grows it from its centre, Space switches to
//! picking a window, and Escape or a right-click cancels.
//!
//! Letting go leaves the selection on screen to adjust: drag an edge or corner handle to
//! realign it, drag inside it to move it (both still snap), nudge it with the arrow keys, then
//! capture with Return, a double-click or the Capture button. A press outside starts afresh.
//!
//! A scrolling capture picks its area the same way. Once it starts, the picker stays up around
//! the area but lets every press and scroll through to what is under it, apart from its own
//! bar: Done (or Return) ends the capture and Cancel (or Escape) drops it.

use rune::{Color, Cursor, Cx, El, Key, KeyEvent, Phase, PopupItem, PopupMenu, Shadow, Spring, SpringPair, TextStyle, Transition, Tx, el, icon, row, text};

use std::sync::Arc;

use crate::hub::{self, Mode};
use crate::platform::WindowInfo;
use crate::snap::{EdgeMap, Snapped, Snapper, along_edge};
use crate::theme::{Theme, metric, type_};
use crate::prefs::{AREA_PADDINGS, padding_label};
use crate::{icons, ui};

/// A drag shorter than this on either side is a stray click, not a selection.
const MIN_SIDE: f32 = 4.0;
/// Barely there: enough for the overlay to take the pointer, not enough to see.
const IDLE_VEIL: f32 = 0.01;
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
    fn cursor(self) -> Cursor {
        match (self.left, self.right, self.top, self.bottom) {
            (true, _, true, _) | (_, true, _, true) => Cursor::ResizeNwse,
            (true, _, _, true) | (_, true, true, _) => Cursor::ResizeNesw,
            (true, _, _, _) | (_, true, _, _) => Cursor::ResizeEw,
            _ => Cursor::ResizeNs,
        }
    }
}

/// What a press on the picker is doing until it's released.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Gesture {
    #[default]
    None,
    /// Dragging out a new selection.
    Draw,
    /// Dragging some edges of the selection, which was `from` when the press began.
    Resize { edges: Edges, from: [f32; 4] },
    /// Dragging the whole selection, held at `grab`.
    Move { from: [f32; 4], grab: [f32; 2] },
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

fn inside([x, y, w, h]: [f32; 4], [px, py]: [f32; 2]) -> bool {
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
fn moved([x, y, w, h]: [f32; 4], d: [f32; 2], bounds: (f32, f32)) -> [f32; 4] {
    [(x + d[0]).clamp(0.0, (bounds.0 - w).max(0.0)).round(), (y + d[1]).clamp(0.0, (bounds.1 - h).max(0.0)).round(), w, h]
}

/// A scrolling capture under way in the selection.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Scrolling {
    /// How tall the capture is so far, in points; zero until its first frame.
    pub height: f32,
    /// The last frame couldn't be joined to the rest: it scrolled too far at once.
    pub lost: bool,
    /// Glimp is doing the scrolling, until the content stops moving.
    pub auto: bool,
}

pub struct Picker {
    /// The display's rectangle in global points (top-left origin), as `CGDisplayBounds`.
    pub display: [f64; 4],
    pub mode: Mode,
    /// The selection in this overlay's points.
    pub sel: Option<[f32; 4]>,
    pub dragging: bool,
    /// Where the pointer is on this display, if it is here: only that display draws a crosshair.
    pub pointer: Option<[f32; 2]>,
    /// Windows on this display, front to back, in this overlay's points.
    pub windows: Vec<(u32, [f32; 4])>,
    /// The window under the pointer in window mode: an index into `windows`.
    pub over: Option<usize>,
    /// Whether selections snap to windows and edges (Settings); ⌘ while dragging turns it off.
    pub snap: bool,
    /// The lines on this display, once the picker's look at the screen has come back.
    pub edges: Option<Arc<EdgeMap>>,
    /// Which capture this picker is showing, so a late screen read for an earlier one is dropped.
    pub session: u64,
    /// Where the drag began, after snapping, and which axes snapped there and at the pointer.
    pub anchor: Option<[f32; 2]>,
    pub anchor_snapped: Snapped,
    pub point_snapped: Snapped,
    /// The selection was squared or centred: its edges aren't where the points snapped.
    pub constrained: bool,
    /// Whether a released selection waits to be adjusted (Settings), rather than capturing.
    pub adjust: bool,
    /// The selection is waiting: to be adjusted, then captured or cancelled.
    pub adjusting: bool,
    pub gesture: Gesture,
    /// Which edges of the selection — left, right, top, bottom — caught on something.
    pub lit: [bool; 4],
    /// The pointer as it is, before snapping: what handles and the cursor go by.
    pub hover: Option<[f32; 2]>,
    /// Extra room captured around the selection, in points.
    pub padding: f32,
    /// Area or Region: what Space returns to from picking a window.
    pub pick_mode: Mode,
    /// The scrolling capture the selection is being used for, once it has started.
    pub scroll: Option<Scrolling>,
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
fn window_under(windows: &[(u32, [f32; 4])], x: f32, y: f32) -> Option<usize> {
    windows.iter().position(|(_, r)| x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3])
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
        }
    }

    /// Reset for a new capture.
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
    }

    /// Back to a blank picker: no selection, pointer, highlight or screen read. Done as a
    /// capture ends, so the frame a hidden picker keeps is blank when it's next shown.
    pub fn reset(&mut self) {
        let mode = self.mode;
        self.begin(mode, Vec::new());
    }

    /// Drop the selection (another display's picker took over).
    pub fn clear(&mut self) {
        self.sel = None;
        self.adjusting = false;
        self.gesture = Gesture::None;
        self.dragging = false;
        self.lit = [false; 4];
    }

    /// What will be captured for `rect`: it, with the padding around it, kept on the display.
    pub fn padded(&self, [x, y, w, h]: [f32; 4]) -> [f32; 4] {
        let (bw, bh) = self.size();
        let p = self.padding.max(0.0);
        let (x0, y0) = ((x - p).max(0.0), (y - p).max(0.0));
        let (x1, y1) = ((x + w + p).min(bw), (y + h + p).min(bh));
        [x0, y0, x1 - x0, y1 - y0]
    }

    /// Capture the waiting selection. For a scrolling capture that starts it, and a second
    /// time ends it.
    pub fn confirm(&mut self) {
        if self.scroll.is_some() {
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

    /// Move the waiting selection by `d` points.
    pub fn nudge(&mut self, d: [f32; 2]) {
        if let (true, Some(rect)) = (self.adjusting, self.sel) {
            self.sel = Some(moved(rect, d, self.size()));
            self.lit = [false; 4];
            self.selection_changed();
        }
    }

    /// Tell the live look at the screen what would be captured now: it has to stop before a
    /// selection that reaches a menu bar is captured (see `watch`).
    pub fn selection_changed(&self) {
        if let Some(rect) = self.sel {
            crate::watch::selection(self.global(self.padded(rect)));
        }
    }

    /// The pointer's shape: resize arrows over a handle, a hand over a waiting selection, the
    /// cross elsewhere, and the arrow when picking a window.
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

    /// `rect` moved by `d`, then nudged onto the nearest edges within reach, with the edges
    /// that caught.
    fn snap_move(&self, rect: [f32; 4], d: [f32; 2], free: bool) -> ([f32; 4], [bool; 4]) {
        let bounds = self.size();
        let [x, y, w, h] = moved(rect, d, bounds);
        let (mid_x, mid_y) = (x + w / 2.0, y + h / 2.0);
        // The nearer catch on each axis wins: the left or the right edge, the top or the bottom.
        let best = |a: Option<f32>, b: Option<f32>| match (a, b) {
            (Some(a), Some(b)) => Some(if a.abs() <= b.abs() { (a, 0) } else { (b, 1) }),
            (Some(a), None) => Some((a, 0)),
            (None, Some(b)) => Some((b, 1)),
            (None, None) => None,
        };
        let shift = |p: [f32; 2], horizontal: bool| {
            let (q, snapped) = self.snap_point(p, free);
            if horizontal { snapped.x.then(|| q[0] - p[0]) } else { snapped.y.then(|| q[1] - p[1]) }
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

    /// `p` snapped to the nearest window edge, display edge or line on screen, unless snapping
    /// is off or `free` (⌘ held).
    pub fn snap_point(&self, p: [f32; 2], free: bool) -> ([f32; 2], Snapped) {
        self.snap_along(p, &[p[1]], &[p[0]], free)
    }

    /// `p` snapped as the end of a selection's edges: its x to what runs past any of the
    /// heights `ys`, its y to what runs past any of `xs`.
    fn snap_along(&self, p: [f32; 2], ys: &[f32], xs: &[f32], free: bool) -> ([f32; 2], Snapped) {
        if !self.snap || free || self.mode == Mode::Window {
            return (p, Snapped::default());
        }
        let rects: Vec<[f32; 4]> = self.windows.iter().map(|(_, r)| *r).collect();
        Snapper { display: self.size(), windows: &rects, edges: self.edges.as_deref() }.snap_along(p, ys, xs)
    }

    /// `p` snapped as the corner of a selection whose opposite corner is `far`: each of the two
    /// sides meeting at it catches what runs along that side, not only what passes through the
    /// corner, where the lines of a panel's or a table's own corner end.
    fn snap_corner(&self, p: [f32; 2], far: [f32; 2], free: bool) -> ([f32; 2], Snapped) {
        self.snap_along(p, &along_edge(p[1], far[1]), &along_edge(p[0], far[0]), free)
    }

    /// `p` snapped as the pointer dragging `edges` of the selection `from`. A side's far end
    /// is the selection's opposite edge when the pointer drags its near end (a corner handle);
    /// a side dragged whole (an edge handle) is looked along at the pointer and at its middle.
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

    /// Space: between dragging an area and clicking a window.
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

    /// The selection in global points.
    fn global(&self, [x, y, w, h]: [f32; 4]) -> [f64; 4] {
        [self.display[0] + x as f64, self.display[1] + y as f64, w as f64, h as f64]
    }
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

/// Which of the selection's edges — left, right, top, bottom — sit where a point snapped.
fn snapped_edges(s: &Picker) -> [bool; 4] {
    let (Some(anchor), Some(point)) = (s.anchor, s.pointer) else { return [false; 4] };
    if s.constrained {
        return [false; 4];
    }
    let (a, p) = (s.anchor_snapped, s.point_snapped);
    let (left, right) = if anchor[0] <= point[0] { (a.x, p.x) } else { (p.x, a.x) };
    let (top, bottom) = if anchor[1] <= point[1] { (a.y, p.y) } else { (p.y, a.y) };
    [left, right, top, bottom]
}

pub fn on_key(_: &mut Picker, ev: &KeyEvent, _: &mut Tx) -> bool {
    // The first display's picker holds the keys for all of them; the hub passes them on.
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

/// Where a press begins: on a waiting selection's handle, inside it, or a new selection.
fn begin_gesture(s: &mut Picker, raw: [f32; 2], clicks: u32, free: bool) {
    if let (true, Some(rect)) = (s.adjusting, s.sel) {
        if clicks >= 2 && inside(rect, raw) {
            s.confirm();
            return;
        }
        if let Some(edges) = handle_at(rect, raw) {
            s.gesture = Gesture::Resize { edges, from: rect };
            return;
        }
        if inside(rect, raw) {
            s.gesture = Gesture::Move { from: rect, grab: raw };
            return;
        }
    }
    // A fresh selection, here and on no other display.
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

fn drag(s: &mut Picker, d: &mut rune::Drag, tx: &mut Tx) {
    tx.instant();
    let bounds = s.size();
    if s.mode == Mode::Window {
        // A click, not a drag: capture the window the press landed on.
        if d.phase == Phase::Up && !d.cancelled() {
            if let Some((id, _)) = window_under(&s.windows, d.x, d.y).and_then(|i| s.windows.get(i)) {
                hub::finish_window(*id);
            }
        }
        return;
    }
    let mods = tx.mods();
    let raw = [d.x, d.y];
    if d.phase == Phase::Down {
        begin_gesture(s, [d.start_x, d.start_y], d.clicks, mods.cmd);
        s.dragging = s.gesture != Gesture::None;
        return;
    }
    // The pointer is a corner of the selection while drawing or resizing it, so its sides
    // catch what runs along them; otherwise it is only a point.
    let (point, snapped) = match (s.gesture, s.anchor) {
        (Gesture::Draw, Some(anchor)) => s.snap_corner(raw, anchor, mods.cmd),
        (Gesture::Resize { edges, from }, _) => s.snap_resize(raw, edges, from, mods.cmd),
        _ => s.snap_point(raw, mods.cmd),
    };
    s.pointer = Some([point[0].clamp(0.0, bounds.0).round(), point[1].clamp(0.0, bounds.1).round()]);
    s.hover = Some(raw);
    match s.gesture {
        Gesture::None => {}
        Gesture::Draw => {
            let anchor = s.anchor.unwrap_or([d.start_x, d.start_y]);
            s.point_snapped = snapped;
            s.constrained = mods.shift || mods.alt;
            let rect = drag_rect((anchor[0], anchor[1]), (point[0], point[1]), bounds, mods.shift, mods.alt);
            s.lit = snapped_edges(s);
            match d.phase {
                Phase::Up => {
                    s.gesture = Gesture::None;
                    s.dragging = false;
                    if d.cancelled() || rect[2] < MIN_SIDE || rect[3] < MIN_SIDE {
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
            let rect = resized(from, edges, point, bounds);
            s.lit = [edges.left && snapped.x, edges.right && snapped.x, edges.top && snapped.y, edges.bottom && snapped.y];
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

/// The scrim outside the selection. It belongs to the content layer, not the glass layer, so it
/// is plain black at Apple's dimming strength (35–45 %), a little deeper under Increase Contrast
/// so the undimmed selection stands out more.
fn scrim(t: &Theme) -> Color {
    Color::BLACK.alpha(if t.increase_contrast { 0.45 } else { 0.4 })
}

fn dim(x: f32, y: f32, w: f32, h: f32, t: &Theme) -> El {
    el().absolute(x, y).size(w.max(0.0), h.max(0.0)).fill(scrim(t)).inert()
}

/// The two strokes every outline in the picker is drawn with: a light hairline, and a dark
/// stroke just outside it, so the line shows over any screen content, light or dark. Increase
/// Contrast makes both solid and the dark one wider.
struct Ink {
    light: Color,
    dark: Color,
    dark_w: f32,
}

impl Ink {
    fn of(t: &Theme) -> Ink {
        if t.increase_contrast {
            Ink { light: Color::WHITE, dark: Color::BLACK.alpha(0.9), dark_w: 1.5 }
        } else {
            Ink { light: Color::WHITE.alpha(0.95), dark: Color::BLACK.alpha(0.45), dark_w: 1.0 }
        }
    }
}

/// The surface of a readout or a piece of the capture bar: the system's regular Liquid Glass,
/// since each holds text. Increase Contrast asks for opaque readouts with a contrasting border,
/// which the native glass can't be made into, so they become the window colour instead.
fn surface(element: El, radius: f32, t: &Theme) -> El {
    if t.increase_contrast {
        element.radius(radius).continuous_corners().fill(t.window.alpha(1.0)).border(1.0, t.contrast_border)
    } else {
        ui::system_glass(element, radius, t)
    }
}

/// Monospaced digits, so the numbers don't jitter as they change.
const READOUT: TextStyle = TextStyle::new(12.0, 590.0).lh(15.0).features("'tnum' 1");
const READOUT_LABEL: TextStyle = TextStyle::new(11.0, 500.0).lh(15.0);
/// How far the readout sits from the pointer, clear of the cross pointer's arms.
const READOUT_GAP: f32 = 16.0;
const READOUT_H: f32 = 26.0;

/// The readout that rides beside the pointer: its coordinates (`X 420  Y 260`) or a selection's
/// size, each part a quiet label and its value. It sits `GAP` off the pointer towards `toward`
/// (a sign on each axis), flipping to the other side near a display's edge.
fn readout(key: &'static str, parts: &[(&'static str, String)], at: [f32; 2], toward: [f32; 2], stage: (f32, f32), t: &Theme) -> El {
    // An estimate of the width, for placing it to the left: tabular digits are about 7.4 pt.
    let chars: f32 = parts.iter().map(|(l, v)| (l.chars().count() + v.chars().count()) as f32 + 1.5).sum();
    let w = (chars * 7.4 + 20.0).ceil();
    let after = |p: f32, size: f32, dir: f32, room: f32| {
        let (fwd, back) = (p + READOUT_GAP, p - READOUT_GAP - size);
        let fits_fwd = fwd + size <= room;
        let fits_back = back >= 0.0;
        if (dir >= 0.0 && fits_fwd) || !fits_back { fwd } else { back }
    };
    let x = after(at[0], w, toward[0], stage.0).clamp(4.0, (stage.0 - w - 4.0).max(4.0));
    let y = after(at[1], READOUT_H, toward[1], stage.1).clamp(4.0, (stage.1 - READOUT_H - 4.0).max(4.0));
    surface(row().key(key).absolute(x, y).w(w).h(READOUT_H).center().gap(10.0), READOUT_H / 2.0, t)
        .inert()
        .children(parts.iter().map(|(label, value)| {
            row()
                .gap(4.0)
                .items_center()
                .children((!label.is_empty()).then(|| text(*label).font(READOUT_LABEL).color(t.secondary)))
                .child(text(value.as_str()).font(READOUT).color(t.label))
        }))
}

/// How big a handle is drawn. What it answers to is `HANDLE_REACH` either side of the edge.
const HANDLE: f32 = 10.0;

/// The eight handles of a waiting selection: its corners and the middles of its edges, white
/// discs ringed in the outline's dark stroke so they show on any backdrop.
fn handles([x, y, w, h]: [f32; 4], t: &Theme) -> Vec<El> {
    let ink = Ink::of(t);
    let spots = [(x, y), (x + w / 2.0, y), (x + w, y), (x + w, y + h / 2.0), (x + w, y + h), (x + w / 2.0, y + h), (x, y + h), (x, y + h / 2.0)];
    spots
        .iter()
        .enumerate()
        .map(|(i, (hx, hy))| {
            el().key(format!("handle-{i}"))
                .absolute(hx - HANDLE / 2.0, hy - HANDLE / 2.0)
                .size(HANDLE, HANDLE)
                .radius(HANDLE / 2.0)
                .fill(Color::WHITE)
                .outline(ink.dark_w, 0.0, ink.dark)
                .box_shadow(Shadow::core_animation(0.0, 1.0, 3.0, Color::BLACK.alpha(0.3)))
                .inert()
        })
        .collect()
}

/// The space between the capture bar and what will be captured.
const BAR_OFFSET: f32 = 12.0;
/// The capture bar stays this far inside the display's edges.
const BAR_MARGIN: f32 = 8.0;

/// The floating toolbar under a waiting selection, laid out as macOS 27 lays out a toolbar:
/// 36 pt capsules of regular glass, `BAR_GAP` apart, each holding its items `BAR_INSET` in so
/// their corners are concentric with it. The selection's captured size and the padding pop-up
/// share the first; Cancel, a text button, has its own; Capture, the one primary action and
/// the one Return takes, is accent-tinted glass on the trailing end.
///
/// It sits outside what will be captured, so it never covers it: below, else above, and only
/// inside, along the bottom, when the selection fills the display.
fn adjust_bar(s: &Picker, sel: [f32; 4], (sw, sh): (f32, f32), t: &Theme) -> El {
    let [x, y, w, h] = s.padded(sel);
    let bar_h = metric::BAR_H;
    let item_radius = metric::concentric(bar_h / 2.0, metric::BAR_INSET);
    let size = format!("{} × {}", w as i32, h as i32);
    let padding_text = padding_label(s.padding);

    // A pop-up button: the padding now, opening a native menu of the choices.
    let padding = ui::bar_slot("adjust-padding", "Padding around the selection".into(), false, t)
        .label("Padding")
        .w_fit()
        .px(10.0)
        .gap(5.0)
        .radius(item_radius)
        .on_press(|s: &mut Picker, tx: &mut Tx| {
            let Some(at) = tx.press_point() else { return };
            let current = s.padding;
            let menu = PopupMenu::new().items(AREA_PADDINGS.iter().map(|p| PopupItem::new(format!("{p}"), padding_label(*p)).checked(*p == current)));
            tx.popup_menu(menu, at.window(), |s: &mut Picker, picked, _| {
                if let Some(v) = picked.and_then(|v| v.parse::<f32>().ok()) {
                    s.padding = v;
                    s.selection_changed();
                    hub::set_area_padding(v);
                }
            });
        })
        .child(icon(&icons::PADDING, 14.0).color(t.label))
        .child(text(padding_text.clone()).font(type_::BODY).color(t.label))
        .child(icon(&icons::CHEVRON_UP_DOWN, 9.0).color(t.secondary));
    // Controls take the arrow: without it they would inherit the picker's cross.
    let piece = |key: &'static str| surface(row().key(key).h(bar_h).px(metric::BAR_INSET).items_center(), bar_h / 2.0, t).hit().cursor(Cursor::Default);
    let selection = piece("adjust-selection")
        .child(text(size.clone()).key("adjust-size").font(type_::BODY.features("'tnum' 1")).color(t.secondary).pl(10.0).pr(4.0))
        .child(padding);
    let cancel = piece("adjust-cancel-group").child(
        ui::bar_slot("adjust-cancel", "Cancel (Escape)".into(), false, t)
            .label("Cancel")
            .w_fit()
            .px(12.0)
            .radius(item_radius)
            .on_press(|_: &mut Picker| hub::cancel_pick())
            .child(text("Cancel").font(type_::BODY).color(t.label)),
    );
    // Tinted Liquid Glass: the system glass, stained with the accent where the native glass
    // can't take a tint itself.
    let (verb, help) = if s.mode == Mode::Scrolling { ("Start", "Start Scrolling Capture (Return)") } else { ("Capture", "Capture (Return)") };
    let capture = surface(el().key("adjust-capture-glass").h(bar_h), bar_h / 2.0, t)
        .hit()
        .cursor(Cursor::Default)
        .child(ui::bar_prominent("adjust-capture", verb, t).help(help).on_press(|s: &mut Picker| s.confirm()));

    // Centred under the selection where it fits, else held to the display's nearer side. Only
    // which of those it is comes from this estimate of its width (generous on purpose); the
    // layout itself is exact.
    let est = 2.0 * metric::BAR_INSET * 3.0
        + 2.0 * metric::BAR_GAP
        + 7.6 * (size.chars().count() + padding_text.chars().count()) as f32
        + 14.0 + 9.0 + 10.0 + 20.0 + 14.0
        + 70.0
        + 7.6 * 7.0 + 36.0;
    place_bar("adjust-bar", "Selection", est, [x, y, w, h], (sw, sh), t).child(selection).child(cancel).child(capture)
}

/// An empty bar for the captured area `[x, y, w, h]`, where a bar goes: outside the area, so
/// it never covers it (below, else above, and only inside, along the bottom, when the area
/// fills the display), and centred on it where a bar about `est` wide fits, else held to the
/// display's nearer side.
fn place_bar(key: &'static str, label: &'static str, est: f32, [x, y, w, h]: [f32; 4], (sw, sh): (f32, f32), t: &Theme) -> El {
    let bar_h = metric::BAR_H;
    let top = if y + h + BAR_OFFSET + bar_h <= sh - BAR_MARGIN {
        y + h + BAR_OFFSET
    } else if y - BAR_OFFSET - bar_h >= BAR_MARGIN {
        y - BAR_OFFSET - bar_h
    } else {
        (y + h - BAR_OFFSET - bar_h).clamp(BAR_MARGIN, (sh - bar_h - BAR_MARGIN).max(BAR_MARGIN))
    };
    let mid = x + w / 2.0;
    let half = (mid - BAR_MARGIN).min(sw - BAR_MARGIN - mid).max(0.0);
    let bar = row().key(key).role("toolbar").label(label).gap(metric::BAR_GAP).items_center().h(bar_h);
    let bar = if est <= 2.0 * half {
        bar.absolute(mid - half, top).w(2.0 * half).justify_center()
    } else if mid < sw / 2.0 {
        bar.absolute(BAR_MARGIN, top).w((sw - 2.0 * BAR_MARGIN).max(0.0)).justify_start()
    } else {
        bar.absolute(BAR_MARGIN, top).w((sw - 2.0 * BAR_MARGIN).max(0.0)).justify_end()
    };
    // The glass materialises as the drag lets go: a small scale and fade on a gentle spring,
    // or a plain fade under Reduce Motion.
    let appear = if t.reduce_motion {
        Transition::opacity()
    } else {
        Transition::scale(0.96).springs(SpringPair::new(Spring::new(0.35, 0.12), Spring::new(0.2, 0.0)))
    };
    bar.transition(appear).enter_in_instant()
}

/// The bar of a scrolling capture under way, in the capture bar's place and its shape: what
/// has been captured so far (or what to do), Cancel, and Done, the one Return takes.
fn scroll_bar(scroll: Scrolling, area: [f32; 4], stage: (f32, f32), t: &Theme) -> El {
    let bar_h = metric::BAR_H;
    let item_radius = metric::concentric(bar_h / 2.0, metric::BAR_INSET);
    // Until it has grown past the area itself there is nothing to report but what to do.
    // While Glimp scrolls the pointer is held in the area, so the way to stop is a key, and
    // the bar says which.
    let grown = scroll.height > area[3] + 0.5;
    let size = format!("{} × {}", area[2] as i32, scroll.height.round() as i32);
    let status = match (scroll.auto, scroll.lost, grown) {
        (true, _, true) => format!("{size}  ·  Press Return to stop"),
        (true, _, false) => "Press Return to stop".to_string(),
        (false, true, _) => "Too fast: scroll back a little".to_string(),
        (false, false, false) => "Scroll to capture".to_string(),
        (false, false, true) => size,
    };
    let piece = |key: &'static str| surface(row().key(key).h(bar_h).px(metric::BAR_INSET).items_center(), bar_h / 2.0, t).hit().cursor(Cursor::Default);
    // Lit, and named for what a press does, while Glimp scrolls. Stopping it leaves the
    // capture running where it is, to scroll on by hand or to end with Done; left alone it
    // ends the capture where the content does.
    let (auto_label, auto_help) = if scroll.auto { ("Stop Scrolling", "Stop Scrolling Here (Space)") } else { ("Auto-Scroll", "Scroll Automatically (Space)") };
    let est = 2.0 * metric::BAR_INSET * 3.0 + 2.0 * metric::BAR_GAP + 7.6 * (status.chars().count() + auto_label.len()) as f32 + 24.0 + 24.0 + 70.0 + 7.6 * 4.0 + 36.0;
    let auto = ui::bar_slot("scroll-auto", auto_help.into(), scroll.auto, t)
        .label(auto_label)
        .w_fit()
        .px(12.0)
        .radius(item_radius)
        .on_press(|s: &mut Picker| hub::set_autoscroll(!s.scroll.is_some_and(|scroll| scroll.auto)))
        .child(text(auto_label).font(type_::BODY).color(t.label));
    let progress = piece("scroll-status-group")
        .child(text(status).key("scroll-status").role("status").font(type_::BODY.features("'tnum' 1")).color(if scroll.lost || scroll.auto { t.label } else { t.secondary }).pl(10.0).pr(8.0))
        .child(auto);
    let cancel = piece("scroll-cancel-group").child(
        ui::bar_slot("scroll-cancel", "Cancel (Escape)".into(), false, t)
            .label("Cancel")
            .w_fit()
            .px(12.0)
            .radius(item_radius)
            .on_press(|_: &mut Picker| hub::cancel_pick())
            .child(text("Cancel").font(type_::BODY).color(t.label)),
    );
    let done = surface(el().key("scroll-done-glass").h(bar_h), bar_h / 2.0, t)
        .hit()
        .cursor(Cursor::Default)
        .child(ui::bar_prominent("scroll-done", "Done", t).help("Finish Capture (Return)").on_press(|s: &mut Picker| s.confirm()));
    place_bar("scroll-bar", "Scrolling capture", est, area, stage, t).child(progress).child(cancel).child(done)
}

/// The picker while a scrolling capture runs: the area at full brightness in the dimmed
/// screen, and its bar. Nothing here but the bar takes the pointer, so scrolling and clicks
/// reach what is being captured (the overlay's input is its hit regions meanwhile; see `hub`).
fn scrolling_view(scroll: Scrolling, [x, y, w, h]: [f32; 4], (sw, sh): (f32, f32), t: &Theme) -> El {
    let ink = Ink::of(t);
    el().key("picker")
        .w_full()
        .h_full()
        .child(dim(0.0, 0.0, sw, y, t))
        .child(dim(0.0, y + h, sw, sh - y - h, t))
        .child(dim(0.0, y, x, h, t))
        .child(dim(x + w, y, sw - x - w, h, t))
        // Just outside the area, though no overlay is ever in a capture.
        .child(el().key("selection").absolute(x - 1.0, y - 1.0).size(w + 2.0, h + 2.0).border(1.0, ink.light).outline(ink.dark_w, 0.0, ink.dark).inert())
        .child(scroll_bar(scroll, [x, y, w, h], (sw, sh), t))
}

pub fn view(s: &Picker, cx: &mut Cx<Picker>) -> El {
    // The overlay covers its display, so the window is the display; reading the window keeps
    // the layout right if the display's resolution changes while the app runs.
    let (sw, sh) = cx.window_size();
    let t = Theme::of(cx);
    if let (Some(scroll), Some(sel)) = (s.scroll, s.sel) {
        return scrolling_view(scroll, s.padded(sel), (sw, sh), &t);
    }
    let ink = Ink::of(&t);
    let mut root = el()
        .key("picker")
        .w_full()
        .h_full()
        .hit()
        .cursor(s.cursor())
        .on_pointer_move_local(|s: &mut Picker, p, tx| {
            tx.instant();
            s.hover = Some([p.window_x, p.window_y]);
            let (at, snapped) = s.snap_point([p.window_x, p.window_y], tx.mods().cmd);
            s.pointer = Some([at[0].round(), at[1].round()]);
            s.point_snapped = snapped;
            s.over = if s.mode == Mode::Window { window_under(&s.windows, p.window_x, p.window_y) } else { None };
        })
        .on_hover_change(|s: &mut Picker, on, _| {
            if !on && !s.dragging {
                s.pointer = None;
                s.hover = None;
                s.over = None;
            }
        })
        .on_secondary_press(|_: &mut Picker, _, _| hub::cancel_pick())
        .on_drag(on_drag);

    match s.sel {
        Some([x, y, w, h]) => {
            // Four dim panels around what will be captured, padding included, leave it at full
            // brightness. Alternating light and dark dashes mark the padding's outer edge.
            let [px, py, pw, ph] = s.padded([x, y, w, h]);
            let dashes = |key: &'static str, color: Color, phase: f32| {
                el().key(key).absolute(px, py).size(pw, ph).border(1.0, color).border_dash(4.0, 4.0).border_dash_phase(phase).inert()
            };
            root = root
                .child(dim(0.0, 0.0, sw, py, &t))
                .child(dim(0.0, py + ph, sw, sh - py - ph, &t))
                .child(dim(0.0, py, px, ph, &t))
                .child(dim(px + pw, py, sw - px - pw, ph, &t))
                .children((s.padding > 0.0).then(|| dashes("padding", ink.light, 0.0)))
                .children((s.padding > 0.0).then(|| dashes("padding-dark", ink.dark, 4.0)))
                .child(el().key("selection").absolute(x, y).size(w, h).border(1.0, ink.light).outline(ink.dark_w, 0.0, ink.dark).inert());
            // Edges that caught on something light up in the accent colour.
            let [left, right, top, bottom] = s.lit;
            let edge = |key: &'static str, ex: f32, ey: f32, ew: f32, eh: f32| el().key(key).absolute(ex, ey).size(ew, eh).fill(t.accent).inert();
            root = root
                .children(left.then(|| edge("snap-left", x - 1.0, y - 1.0, 2.0, h + 2.0)))
                .children(right.then(|| edge("snap-right", x + w - 1.0, y - 1.0, 2.0, h + 2.0)))
                .children(top.then(|| edge("snap-top", x - 1.0, y - 1.0, w + 2.0, 2.0)))
                .children(bottom.then(|| edge("snap-bottom", x - 1.0, y + h - 1.0, w + 2.0, 2.0)));
            if s.adjusting && s.gesture == Gesture::None {
                root = root.children(handles([x, y, w, h], &t)).child(adjust_bar(s, [x, y, w, h], (sw, sh), &t));
            } else {
                // The size rides at the pointer, on the outside of the corner it drags, so it
                // never covers the selection's edge.
                let at = s.pointer.unwrap_or([x + w, y + h]);
                let toward = [if at[0] >= x + w / 2.0 { 1.0 } else { -1.0 }, if at[1] >= y + h / 2.0 { 1.0 } else { -1.0 }];
                root = root.child(readout("size", &[("", format!("{} × {}", pw as i32, ph as i32))], at, toward, (sw, sh), &t));
            }
        }
        None => {
            root = root.fill(Color::BLACK.alpha(IDLE_VEIL));
            if let Some((_, [x, y, w, h])) = s.over.and_then(|i| s.windows.get(i)) {
                // The tint macOS lays over a window about to be captured, in the window's own
                // corner shape; Increase Contrast rings it in the outline's dark stroke too.
                let highlight = el()
                    .key("window-highlight")
                    .absolute(*x, *y)
                    .size(*w, *h)
                    .radius(metric::WINDOW_RADIUS)
                    .continuous_corners()
                    .fill(t.accent.alpha(0.24))
                    .border(2.0, t.accent)
                    .inert();
                root = root.child(if t.increase_contrast { highlight.outline(ink.dark_w, 0.0, ink.dark) } else { highlight });
            }
            // No guide lines: the system pointer marks the spot, and an annotation beside it
            // gives its coordinates (HIG › Pointing devices). No instructions by the pointer.
            if let Some([px, py]) = s.pointer.filter(|_| s.mode != Mode::Window && !s.adjusting) {
                root = root.child(readout("coordinates", &[("X", format!("{}", px as i32)), ("Y", format!("{}", py as i32))], [px, py], [1.0, 1.0], (sw, sh), &t));
            }
        }
    }
    root
}

#[cfg(test)]
mod tests {
    use super::*;

    const B: (f32, f32) = (800.0, 600.0);

    #[test]
    fn drag_rect_normalises_any_direction() {
        assert_eq!(drag_rect((10.0, 10.0), (110.0, 60.0), B, false, false), [10.0, 10.0, 100.0, 50.0]);
        assert_eq!(drag_rect((110.0, 60.0), (10.0, 10.0), B, false, false), [10.0, 10.0, 100.0, 50.0]);
    }

    #[test]
    fn drag_rect_stays_on_the_display() {
        assert_eq!(drag_rect((700.0, 500.0), (900.0, 700.0), B, false, false), [700.0, 500.0, 100.0, 100.0]);
        assert_eq!(drag_rect((50.0, 50.0), (-20.0, -20.0), B, false, false), [0.0, 0.0, 50.0, 50.0]);
    }

    #[test]
    fn shift_squares_and_option_centres() {
        assert_eq!(drag_rect((100.0, 100.0), (200.0, 140.0), B, true, false), [100.0, 100.0, 100.0, 100.0]);
        assert_eq!(drag_rect((300.0, 300.0), (240.0, 280.0), B, true, false), [240.0, 240.0, 60.0, 60.0], "up and left stays square");
        assert_eq!(drag_rect((300.0, 300.0), (350.0, 320.0), B, false, true), [250.0, 280.0, 100.0, 40.0], "grown from the centre");
        assert_eq!(drag_rect((300.0, 300.0), (350.0, 320.0), B, true, true), [250.0, 250.0, 100.0, 100.0]);
    }

    #[test]
    fn windows_are_clipped_to_the_display_in_its_own_points() {
        let windows = [
            WindowInfo { id: 7, bounds: [1900.0, 100.0, 400.0, 300.0] }, // straddles both displays
            WindowInfo { id: 8, bounds: [100.0, 100.0, 300.0, 200.0] },  // on the first only
        ];
        let second = windows_on(&windows, [1920.0, 0.0, 1920.0, 1080.0]);
        assert_eq!(second, vec![(7, [0.0, 100.0, 380.0, 300.0])]);
        let first = windows_on(&windows, [0.0, 0.0, 1920.0, 1080.0]);
        assert_eq!(first.len(), 2);
        assert_eq!(first[0], (7, [1900.0, 100.0, 20.0, 300.0]));
    }

    #[test]
    fn window_mode_picks_the_front_most_window_and_space_toggles() {
        let mut p = Picker::new([0.0, 0.0, 800.0, 600.0]);
        p.begin(Mode::Area, vec![(1, [100.0, 100.0, 200.0, 200.0]), (2, [0.0, 0.0, 800.0, 600.0])]);
        assert_eq!(window_under(&p.windows, 150.0, 150.0), Some(0));
        assert_eq!(window_under(&p.windows, 10.0, 10.0), Some(1));
        p.pointer = Some([150.0, 150.0]);
        p.toggle_window_mode();
        assert_eq!((p.mode, p.over), (Mode::Window, Some(0)), "the window under the pointer lights up at once");
        p.toggle_window_mode();
        assert_eq!((p.mode, p.over), (Mode::Area, None));
        p.begin(Mode::Region, vec![(1, [100.0, 100.0, 200.0, 200.0])]);
        p.toggle_window_mode();
        p.toggle_window_mode();
        assert_eq!(p.mode, Mode::Region, "a region capture returns to region");
        let mut rt = rune::Runtime::new(p, view, B, rune::Env { system_dark: true, scale: 2.0 });
        rt.state.mode = Mode::Window;
        rt.frame(0.0);
        rt.pointer_move(150.0, 150.0);
        rt.frame(0.0);
        assert_eq!(rt.cursor(), Cursor::Default, "picking a window uses the arrow");
        let mut p = std::mem::replace(&mut rt.state, Picker::new([0.0; 4]));
        p.mode = Mode::Fullscreen;
        p.toggle_window_mode();
        assert_eq!(p.mode, Mode::Fullscreen, "fullscreen has no window mode");
    }

    fn runtime() -> rune::Runtime<Picker> {
        let mut p = Picker::new([0.0, 0.0, 800.0, 600.0]);
        p.begin(Mode::Area, Vec::new());
        let mut rt = rune::Runtime::new(p, view, B, rune::Env { system_dark: true, scale: 2.0 });
        rt.frame(0.0);
        rt
    }

    #[test]
    fn the_cross_pointer_and_coordinates_follow_the_pointer() {
        let mut rt = runtime();
        assert!(rt.find("coordinates").is_none(), "nothing until the pointer is on this display");
        rt.pointer_move(320.0, 240.0);
        rt.frame(0.0);
        assert_eq!(rt.state.pointer, Some([320.0, 240.0]));
        assert!(rt.find("coordinates").is_some());
        assert!(rt.find("cross-v").is_none() && rt.find("cross-h").is_none(), "no guide lines");
        assert_eq!(rt.cursor(), Cursor::Crosshair, "the system's precise-selection pointer");
    }

    #[test]
    fn dragging_selects_an_area_with_its_size_at_the_pointer() {
        let mut rt = runtime();
        rt.pointer_down(100.0, 80.0);
        rt.pointer_move(300.0, 200.0);
        rt.frame(0.0);
        assert_eq!(rt.state.sel, Some([100.0, 80.0, 200.0, 120.0]), "the selection follows the drag");
        assert!(rt.find("size").is_some(), "with its size readout");
        assert!(rt.find("coordinates").is_none(), "which replaces the coordinates");
        rt.pointer_up(300.0, 200.0);
        rt.frame(0.0);
        assert_eq!(rt.state.sel, Some([100.0, 80.0, 200.0, 120.0]), "released, the selection waits to be adjusted");
        assert!(rt.state.adjusting && !rt.state.dragging);
        assert!(rt.find("adjust-bar").is_some() && rt.find("handle-0").is_some(), "with its handles and Capture bar");
    }

    /// A picker on an empty 800 × 600 display with a selection waiting at 200,150 300×200.
    fn waiting() -> rune::Runtime<Picker> {
        let mut p = Picker::new([0.0, 0.0, 800.0, 600.0]);
        p.begin(Mode::Area, Vec::new());
        let mut rt = rune::Runtime::new(p, view, B, rune::Env { system_dark: true, scale: 2.0 });
        rt.frame(0.0);
        rt.pointer_down(200.0, 150.0);
        rt.pointer_move(300.0, 250.0);
        rt.pointer_move(500.0, 350.0);
        rt.pointer_up(500.0, 350.0);
        rt.frame(0.0);
        assert_eq!(rt.state.sel, Some([200.0, 150.0, 300.0, 200.0]));
        rt
    }

    fn drag(rt: &mut rune::Runtime<Picker>, from: (f32, f32), to: (f32, f32)) {
        rt.pointer_down(from.0, from.1);
        rt.pointer_move((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0);
        rt.pointer_move(to.0, to.1);
        rt.pointer_up(to.0, to.1);
        rt.frame(0.0);
    }

    #[test]
    fn an_edge_handle_moves_only_that_edge() {
        let mut rt = waiting();
        drag(&mut rt, (500.0, 250.0), (560.0, 230.0));
        assert_eq!(rt.state.sel, Some([200.0, 150.0, 360.0, 200.0]), "the right edge moved; the height didn't");
        assert!(rt.state.adjusting, "still waiting");
    }

    #[test]
    fn a_corner_handle_moves_two_edges() {
        let mut rt = waiting();
        drag(&mut rt, (203.0, 148.0), (150.0, 100.0));
        assert_eq!(rt.state.sel, Some([150.0, 100.0, 350.0, 250.0]));
    }

    #[test]
    fn a_corner_handle_snaps_both_its_edges_to_a_panels_corner() {
        let mut rt = waiting();
        // A grey panel from (150, 100) to the bottom right: its left and top edges end at its
        // corner, so neither runs both ways past a pointer there.
        let luma = (0..800 * 600).map(|i| if i % 800 >= 150 && i / 800 >= 100 { 100 } else { 255 }).collect();
        rt.state.edges = Some(Arc::new(EdgeMap::from_luma(800, 600, 1.0, luma)));
        for to in [(153.0, 97.0), (146.0, 105.0), (154.0, 104.0), (145.0, 95.0)] {
            let [x, y, ..] = rt.state.sel.unwrap();
            rt.pointer_down(x + 1.0, y + 1.0);
            rt.pointer_move(180.0, 130.0);
            rt.pointer_move(to.0, to.1);
            rt.frame(0.0);
            assert_eq!(rt.state.sel, Some([150.0, 100.0, 350.0, 250.0]), "dragged to {to:?}");
            assert!(rt.state.lit[0] && rt.state.lit[2], "left and top are lit at {to:?}");
            rt.pointer_up(to.0, to.1);
            rt.frame(0.0);
            // Pull it away again for the next approach.
            drag(&mut rt, (150.0, 100.0), (200.0, 150.0));
        }
    }

    #[test]
    fn dragging_inside_moves_the_selection() {
        let mut rt = waiting();
        drag(&mut rt, (350.0, 250.0), (400.0, 280.0));
        assert_eq!(rt.state.sel, Some([250.0, 180.0, 300.0, 200.0]));
    }

    #[test]
    fn a_moved_selection_snaps_to_a_window() {
        let mut p = Picker::new([0.0, 0.0, 800.0, 600.0]);
        p.begin(Mode::Area, vec![(1, [100.0, 100.0, 600.0, 400.0])]);
        p.adjusting = true;
        p.sel = Some([200.0, 150.0, 300.0, 200.0]);
        let mut rt = rune::Runtime::new(p, view, B, rune::Env { system_dark: true, scale: 2.0 });
        rt.frame(0.0);
        // Move it left by 95: its left edge ends 5 pt from the window's, and catches.
        drag(&mut rt, (350.0, 250.0), (255.0, 250.0));
        assert_eq!(rt.state.sel, Some([100.0, 150.0, 300.0, 200.0]));
        assert!(rt.state.lit[0], "the left edge is lit");
    }

    #[test]
    fn a_press_outside_starts_a_new_selection() {
        let mut rt = waiting();
        drag(&mut rt, (600.0, 450.0), (700.0, 520.0));
        assert_eq!(rt.state.sel, Some([600.0, 450.0, 100.0, 70.0]));
    }

    #[test]
    fn the_capture_bar_takes_its_own_presses() {
        let mut rt = waiting();
        let (x, y) = rt.find("adjust-capture").expect("the Capture button is shown");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        // Without a hub nothing is captured; what matters is the press didn't start a new
        // selection under the bar.
        assert_eq!(rt.state.sel, Some([200.0, 150.0, 300.0, 200.0]));
    }

    #[test]
    fn the_capture_bar_stays_on_the_display_and_off_the_selection() {
        // Low and to the right: no room below, so the bar goes above, held in from the edge.
        let mut p = Picker::new([0.0, 0.0, 800.0, 600.0]);
        p.begin(Mode::Area, Vec::new());
        p.adjusting = true;
        p.sel = Some([600.0, 400.0, 190.0, 180.0]);
        let mut rt = rune::Runtime::new(p, view, B, rune::Env { system_dark: true, scale: 2.0 });
        rt.frame(0.0);
        for key in ["adjust-size", "adjust-padding", "adjust-cancel", "adjust-capture"] {
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is shown"));
            assert!((0.0..=800.0).contains(&x) && (0.0..=600.0).contains(&y), "{key} is on the display");
            assert!(y < 400.0, "{key} is above the selection, not over it");
        }
    }

    #[test]
    fn the_size_readout_sits_outside_the_corner_being_dragged() {
        let mut rt = runtime();
        rt.pointer_down(500.0, 400.0);
        rt.pointer_move(400.0, 300.0);
        rt.pointer_move(300.0, 200.0);
        rt.frame(0.0);
        let (x, y) = rt.find("size").expect("the size is shown");
        assert!(x < 300.0 && y < 200.0, "up and to the left of the top-left corner, not over the selection");
    }

    #[test]
    fn arrows_nudge_and_the_cursor_shows_what_a_press_will_do() {
        let mut rt = waiting();
        rt.state.nudge([10.0, -1.0]);
        assert_eq!(rt.state.sel, Some([210.0, 149.0, 300.0, 200.0]));
        rt.state.nudge([1000.0, 0.0]);
        assert_eq!(rt.state.sel, Some([500.0, 149.0, 300.0, 200.0]), "kept on the display");
        let cursor_at = |rt: &mut rune::Runtime<Picker>, x: f32, y: f32| {
            rt.pointer_move(x, y);
            rt.frame(0.0);
            rt.cursor()
        };
        assert_eq!(cursor_at(&mut rt, 500.0, 149.0), Cursor::ResizeNwse, "top-left corner");
        assert_eq!(cursor_at(&mut rt, 650.0, 349.0), Cursor::ResizeNs, "bottom edge");
        assert_eq!(cursor_at(&mut rt, 650.0, 250.0), Cursor::Grab, "inside");
        assert_eq!(cursor_at(&mut rt, 100.0, 100.0), Cursor::Crosshair, "outside");
        for key in ["adjust-capture", "adjust-cancel", "adjust-padding", "adjust-size"] {
            let (x, y) = rt.find(key).expect("the bar is shown");
            assert_eq!(cursor_at(&mut rt, x + 4.0, y + 4.0), Cursor::Default, "the arrow over {key}");
        }
    }

    #[test]
    fn with_adjusting_off_a_release_captures_at_once() {
        let mut p = Picker::new([0.0, 0.0, 800.0, 600.0]);
        p.begin(Mode::Area, Vec::new());
        p.adjust = false;
        let mut rt = rune::Runtime::new(p, view, B, rune::Env { system_dark: true, scale: 2.0 });
        rt.frame(0.0);
        drag(&mut rt, (100.0, 100.0), (300.0, 250.0));
        assert_eq!((rt.state.sel, rt.state.adjusting), (None, false), "handed off on release");
    }

    #[test]
    fn a_scrolling_capture_starts_from_the_selection_and_shows_how_far_it_got() {
        let mut rt = waiting();
        rt.update(|p, _| p.mode = Mode::Scrolling);
        rt.frame(0.0);
        assert!(rt.find("adjust-capture").is_some(), "the selection waits to be started");
        rt.update(|p, _| p.confirm());
        rt.frame(0.0);
        assert_eq!(rt.state.scroll, Some(Scrolling::default()), "Return starts it");
        assert!(!rt.state.adjusting && rt.state.sel.is_some(), "the area stays marked");
        assert!(rt.find("handle-0").is_none(), "but can no longer be adjusted");
        for key in ["scroll-status", "scroll-cancel", "scroll-done"] {
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is shown"));
            assert!(y > 350.0 && (0.0..=800.0).contains(&x), "{key} is below the area");
        }
        // A drag across the area does nothing: it is the app underneath's to take.
        drag(&mut rt, (250.0, 200.0), (400.0, 300.0));
        assert_eq!(rt.state.sel, Some([200.0, 150.0, 300.0, 200.0]));
        rt.update(|p, _| p.scroll = Some(Scrolling { height: 1240.0, lost: true, auto: true }));
        rt.frame(0.0);
        assert!(rt.find("scroll-status").is_some() && rt.find("scroll-done").is_some(), "the bar stays while it reports");
        let (x, y) = rt.find("scroll-auto").expect("with the switch for scrolling automatically");
        assert!(y > 350.0 && (0.0..=800.0).contains(&x));
        rt.state.reset();
        assert_eq!((rt.state.scroll, rt.state.sel), (None, None), "ending it clears the picker");
    }

    #[test]
    fn padding_grows_the_capture_and_stays_on_the_display() {
        let mut p = Picker::new([0.0, 0.0, 800.0, 600.0]);
        p.padding = 16.0;
        assert_eq!(p.padded([100.0, 100.0, 200.0, 100.0]), [84.0, 84.0, 232.0, 132.0]);
        assert_eq!(p.padded([4.0, 500.0, 200.0, 96.0]), [0.0, 484.0, 220.0, 116.0], "clipped at the display's edges");
        p.padding = 0.0;
        assert_eq!(p.padded([100.0, 100.0, 200.0, 100.0]), [100.0, 100.0, 200.0, 100.0]);
    }

    #[test]
    fn a_padded_selection_shows_its_margin_and_captured_size() {
        let mut rt = waiting();
        rt.state.padding = 8.0;
        rt.state.nudge([0.0, 0.0]);
        rt.pointer_move(700.0, 500.0);
        rt.frame(0.0);
        assert!(rt.find("padding").is_some(), "the dashed outline marks the padding");
        assert!(rt.find("adjust-padding").is_some(), "and the bar can change it");
        assert_eq!(rt.state.sel, Some([200.0, 150.0, 300.0, 200.0]), "the selection itself is unchanged");
    }

    #[test]
    fn handles_are_found_near_corners_then_edges() {
        let r = [100.0, 100.0, 200.0, 100.0];
        assert_eq!(handle_at(r, [102.0, 97.0]), Some(Edges { left: true, top: true, ..Edges::default() }));
        assert_eq!(handle_at(r, [200.0, 205.0]), Some(Edges { bottom: true, ..Edges::default() }));
        assert_eq!(handle_at(r, [200.0, 150.0]), None, "the middle is for moving");
        assert_eq!(handle_at(r, [400.0, 150.0]), None, "far outside");
        // A thin selection: the nearer of two edges in reach.
        assert_eq!(handle_at([100.0, 100.0, 10.0, 100.0], [108.0, 150.0]), Some(Edges { right: true, ..Edges::default() }));
    }

    #[test]
    fn a_drag_snaps_to_a_window_and_shows_which_edges_caught() {
        let mut p = Picker::new([0.0, 0.0, 800.0, 600.0]);
        p.begin(Mode::Area, vec![(1, [100.0, 100.0, 300.0, 200.0])]);
        let mut rt = rune::Runtime::new(p, view, B, rune::Env { system_dark: true, scale: 2.0 });
        rt.frame(0.0);
        // Press a little off the window's top-left corner, release a little off its bottom-right.
        rt.pointer_down(104.0, 96.0);
        rt.pointer_move(250.0, 200.0);
        rt.pointer_move(395.0, 305.0);
        rt.frame(0.0);
        assert_eq!(rt.state.sel, Some([100.0, 100.0, 300.0, 200.0]), "exactly the window");
        for key in ["snap-left", "snap-right", "snap-top", "snap-bottom"] {
            assert!(rt.find(key).is_some(), "{key} is lit");
        }
        rt.pointer_up(395.0, 305.0);
        rt.frame(0.0);
    }

    #[test]
    fn with_snapping_off_the_drag_is_exact() {
        let mut p = Picker::new([0.0, 0.0, 800.0, 600.0]);
        p.begin(Mode::Area, vec![(1, [100.0, 100.0, 300.0, 200.0])]);
        p.snap = false;
        let mut rt = rune::Runtime::new(p, view, B, rune::Env { system_dark: true, scale: 2.0 });
        rt.frame(0.0);
        rt.pointer_down(104.0, 96.0);
        rt.pointer_move(395.0, 305.0);
        rt.frame(0.0);
        assert_eq!(rt.state.sel, Some([104.0, 96.0, 291.0, 209.0]));
        assert!(rt.find("snap-left").is_none());
    }

    #[test]
    fn selection_maps_to_global_points() {
        // A display to the left of the primary one has a negative origin.
        let p = Picker::new([-1920.0, 120.0, 1920.0, 1080.0]);
        assert_eq!(p.global([100.0, 50.0, 300.0, 200.0]), [-1820.0, 170.0, 300.0, 200.0]);
    }
}
