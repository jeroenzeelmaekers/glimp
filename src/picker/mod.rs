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

mod geometry;
pub mod snap;
mod view;
#[cfg(test)]
mod tests;

pub use geometry::{Edges, drag_rect, handle_at, resized, windows_on};
pub use view::view;

use std::sync::Arc;

use rune::{Cursor, Key, KeyEvent, Phase, Tx};

use crate::capture::Mode;
use crate::picker::snap::{EdgeMap, Snapped, Snapper, along_edge};
use crate::hub;

use geometry::{inside, moved, window_under};

/// A drag shorter than this on either side is a stray click, not a selection.
const MIN_SIDE: f32 = 4.0;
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
            crate::capture::watch::selection(self.global(self.padded(rect)));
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
