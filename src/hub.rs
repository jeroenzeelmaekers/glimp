//! The coordinator: owns the handles to every surface and runs a capture from start to finish.
//!
//! Start (shortcut or menu) → the pickers show → the picker reports a rectangle → a worker
//! thread captures it → the result is saved, copied and shown in the quick-access overlay.
//!
//! A scrolling capture has one more step: its picker stays up while a worker joins the frames
//! of the area as it scrolls (`scroll`), until Done or Cancel.

use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use rune::{AppHandle, OverlayHandle, OverlayInput, Shortcut, ShortcutError, ShortcutId};

use crate::editor::{self, Editor};
use crate::picker::Picker;
use crate::prefs::Prefs;
use crate::quick::{Item, Quick};
use crate::settings::Root;
use crate::shot::{self, Shot};
use crate::toast::{self, Toast};
use crate::platform;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    /// Drag an area; it's captured the moment the drag ends.
    Area,
    /// Drag a region, then adjust it: its edges snap, can be dragged and nudged, and padding
    /// can be added, before Return or the Capture button takes it.
    Region,
    /// Capture the window that is clicked.
    Window,
    /// Capture the whole display under the pointer.
    Fullscreen,
    /// Pick a region as `Region` does, then capture it as it is scrolled, joined into one
    /// tall image.
    Scrolling,
}

pub struct Hub {
    pub root: AppHandle<Root>,
    pub editor: AppHandle<Editor>,
    pub pickers: Vec<OverlayHandle<Picker>>,
    pub quick: OverlayHandle<Quick>,
    pub toast: OverlayHandle<Toast>,
    /// Each display's rectangle in global points, in the same order as `pickers`.
    pub displays: Vec<[f64; 4]>,
    pub prefs: Arc<Mutex<Prefs>>,
    /// The global shortcut registered for each capture mode.
    pub shortcuts: Mutex<Vec<(Mode, ShortcutId)>>,
}

impl Mode {
    /// The modes that have a global shortcut, in the order Settings lists them.
    pub const SHORTCUT_ORDER: [Mode; 5] = [Mode::Area, Mode::Region, Mode::Window, Mode::Fullscreen, Mode::Scrolling];

    pub fn title(self) -> &'static str {
        match self {
            Mode::Area => "Capture area",
            Mode::Region => "Capture region",
            Mode::Window => "Capture window",
            Mode::Fullscreen => "Capture fullscreen",
            Mode::Scrolling => "Capture scrolling",
        }
    }
}

fn register(hub: &Hub, mode: Mode, shortcut: Shortcut) -> Result<ShortcutId, ShortcutError> {
    hub.root.register_shortcut_named(shortcut, format!("glimp.{mode:?}").to_lowercase(), mode.title(), move |_, _| start(mode))
}

/// Registers the shortcuts in the preferences. Call on the app thread once it runs. Returns the
/// modes whose shortcut couldn't be registered (another app holds it, say).
pub fn register_shortcuts() -> Vec<(Mode, ShortcutError)> {
    let Some(hub) = get() else { return Vec::new() };
    let prefs = prefs();
    let mut failed = Vec::new();
    let mut ids = hub.shortcuts.lock().unwrap_or_else(|e| e.into_inner());
    for mode in Mode::SHORTCUT_ORDER {
        let Ok(shortcut) = prefs.shortcut(mode).parse::<Shortcut>() else { continue };
        match register(hub, mode, shortcut) {
            Ok(id) => ids.push((mode, id)),
            Err(err) => failed.push((mode, err)),
        }
    }
    failed
}

/// Replaces `mode`'s shortcut. The new one is registered before the old one is released, so a
/// refused shortcut (one another app holds) leaves the old one working.
pub fn set_shortcut(mode: Mode, next: Option<&Shortcut>) -> Result<(), ShortcutError> {
    let Some(hub) = get() else { return Ok(()) };
    let new_id = next.map(|shortcut| register(hub, mode, shortcut.clone())).transpose()?;
    let mut ids = hub.shortcuts.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(at) = ids.iter().position(|(m, _)| *m == mode) {
        let (_, old) = ids.remove(at);
        let _ = hub.root.unregister_shortcut(old);
    }
    if let Some(id) = new_id {
        ids.push((mode, id));
    }
    Ok(())
}

static HUB: OnceLock<Hub> = OnceLock::new();
static NEXT_ID: AtomicU64 = AtomicU64::new(1);
/// How long a pick is watched for (see `watch`) before it falls back to a screenshot on release.
const WATCH_LIMIT: Duration = Duration::from_secs(30);
static SESSION: AtomicU64 = AtomicU64::new(0);
/// Whether the pickers are up, and whether they are picking a window rather than an area.
static PICKING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static PICKING_WINDOW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Whether the pick is for a scrolling capture, which has no window to switch to.
static PICKING_SCROLL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The pick whose scrolling capture is running; zero when none is.
static SCROLL: AtomicU64 = AtomicU64::new(0);
/// What the running scrolling capture has been asked to do: one of the three below.
static SCROLL_ASKED: AtomicU8 = AtomicU8::new(SCROLL_RUN);
const SCROLL_RUN: u8 = 0;
const SCROLL_FINISH: u8 = 1;
const SCROLL_CANCEL: u8 = 2;
/// How often a scrolling capture looks for a new frame while the screen is still.
const SCROLL_POLL: Duration = Duration::from_millis(4);
/// How often the picker is told how tall the capture has grown.
const SCROLL_REPORT: Duration = Duration::from_millis(80);
/// Whether the running scrolling capture is doing the scrolling itself.
static SCROLL_AUTO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// How often it scrolls then, and how far each time as a share of the area's height (kept
/// between 2 and 12 points): about half a height a second, slow enough to read along and
/// stop at a chosen line, in steps small enough to look smooth.
const AUTO_EVERY: Duration = Duration::from_millis(16);
const AUTO_STEP: f64 = 0.008;
/// Scrolled for this long with nothing moving, the content is at its end, and so is the capture.
const AUTO_END: Duration = Duration::from_millis(900);

pub fn install(hub: Hub) {
    HUB.set(hub).ok();
}

pub fn get() -> Option<&'static Hub> {
    HUB.get()
}

pub fn prefs() -> Prefs {
    get().map(|h| h.prefs.lock().unwrap_or_else(|e| e.into_inner()).clone()).unwrap_or_default()
}

/// Begin a capture. Safe to call from any thread.
pub fn start(mode: Mode) {
    let Some(hub) = get() else { return };
    crate::trace::mark_with(|| format!("start {mode:?}"));
    if !platform::has_capture_permission() {
        // The first call shows the system prompt; later ones do nothing, so also open Settings.
        if !platform::request_capture_permission() {
            hub.root.update(|s, _| s.permission = false);
            hub.root.open();
            hub.root.focus();
        }
        return;
    }
    // A scrolling capture still running is dropped: its picker is needed, or in the way.
    if SCROLL.load(Ordering::Relaxed) != 0 {
        cancel_pick();
    }
    match mode {
        Mode::Fullscreen => {
            let point = platform::pointer_location();
            let display = hub
                .displays
                .iter()
                .copied()
                .find(|d| point.0 >= d[0] && point.0 < d[0] + d[2] && point.1 >= d[1] && point.1 < d[1] + d[3])
                .or_else(|| hub.displays.first().copied());
            if let Some(display) = display {
                capture(display, mode);
            }
        }
        Mode::Area | Mode::Region | Mode::Window | Mode::Scrolling => {
            // Read once per capture: the pickers hit-test against this snapshot, so what is
            // highlighted is what was on screen when the capture began.
            let windows = platform::window_list();
            // Area captures on release, exactly where dragged; Region snaps, then waits to be
            // adjusted, and so does the area of a scrolling capture.
            let region = matches!(mode, Mode::Region | Mode::Scrolling);
            let (snap, adjust, padding) = { let p = prefs(); (region && p.snap_area, region, p.area_padding) };
            let session = SESSION.fetch_add(1, Ordering::Relaxed) + 1;
            PICKING.store(true, Ordering::Relaxed);
            PICKING_WINDOW.store(mode == Mode::Window, Ordering::Relaxed);
            PICKING_SCROLL.store(mode == Mode::Scrolling, Ordering::Relaxed);
            for (picker, display) in hub.pickers.iter().zip(&hub.displays) {
                let local = crate::picker::windows_on(&windows, *display);
                // Urgent: the picker's first frame is drawn now, not at the display's next turn.
                picker.update_urgent(move |p, _| {
                    p.begin(mode, local);
                    (p.snap, p.adjust, p.padding, p.session) = (snap, adjust, padding, session);
                });
                picker.show();
                if crate::trace::on() {
                    picker.after_presented(|_, outcome, _| crate::trace::mark_with(|| format!("picker presented ({})", outcome.is_presented())));
                }
            }
            // One key owner, even with several full-display surfaces.
            if let Some(first) = hub.pickers.first() {
                first.request_keys();
            }
            crate::trace::mark("  pickers asked to show");
            // While the pointer travels to where the selection starts: begin watching the
            // displays, so the capture is a copy out of the newest frame the moment the drag is
            // let go, not a screenshot asked for then (`watch`). A snapping pick also reads
            // each display's first frame for the lines inside apps worth snapping to. The
            // pickers are left out of what is watched, as of every capture. Picking a window
            // needs none of it: a window is captured by itself, not off a display.
            if mode == Mode::Window {
                return;
            }
            let pickers: Vec<_> = if snap { hub.pickers.iter().cloned().zip(hub.displays.iter().copied()).collect() } else { Vec::new() };
            watch_pick(session, pickers);
        }
    }
}

/// Watches the displays for pick `session`, off this thread, and gives each of `snapping`'s
/// pickers the lines on its display.
fn watch_pick(session: u64, snapping: Vec<(OverlayHandle<Picker>, [f64; 4])>) {
    // A picker left open (a region waiting to be adjusted, say) shouldn't keep the screen
    // streaming: after a while its capture is a screenshot again. A scrolling capture lives
    // off the stream, and ends it itself.
    let _ = rune::task::spawn_after("glimp.watch-limit", WATCH_LIMIT, move || {
        if SCROLL.load(Ordering::Relaxed) != session {
            crate::watch::end(session);
        }
    });
    worker("glimp.pick", move || {
        crate::watch::begin(session);
        for (picker, display) in snapping {
            if SESSION.load(Ordering::Relaxed) != session {
                break;
            }
            let map = match crate::watch::luma(display, Duration::from_millis(600)) {
                Some((w, h, scale, luma)) => Some(crate::snap::EdgeMap::from_luma(w, h, scale, luma)),
                // No frame came: one look at the screen, as a screenshot.
                None => platform::capture_rect(display).ok().map(|shot| crate::snap::EdgeMap::from_shot(&shot)),
            };
            if let Some(map) = map.map(Arc::new) {
                crate::trace::mark("  edge map ready");
                picker.update(move |p, _| {
                    if p.session == session {
                        p.edges = Some(map);
                    }
                });
            }
        }
        // A pick that ended, or went to picking a window, before the watch began must not
        // leave it running.
        if SESSION.load(Ordering::Relaxed) != session || !PICKING.load(Ordering::Relaxed) || PICKING_WINDOW.load(Ordering::Relaxed) {
            crate::watch::end(session);
        }
    });
}

/// Take the pickers off the screen.
fn hide_pickers() {
    let Some(hub) = get() else { return };
    PICKING.store(false, Ordering::Relaxed);
    for picker in &hub.pickers {
        // Clear it before it hides: a hidden picker keeps its last frame and shows it for a
        // moment when it's next revealed, so that frame must not hold the old selection.
        picker.update(|p, _| p.reset());
        // A scrolling capture had it let presses through.
        picker.set_input(OverlayInput::All);
        picker.hide();
    }
}

pub fn cancel_pick() {
    // A scrolling capture under way ends with the pick, and delivers nothing.
    SCROLL_ASKED.store(SCROLL_CANCEL, Ordering::Relaxed);
    hide_pickers();
    crate::watch::end_any();
}

/// A picker began a new selection: the others drop theirs.
pub fn picker_started(display: [f64; 4]) {
    let Some(hub) = get() else { return };
    for (picker, d) in hub.pickers.iter().zip(&hub.displays) {
        if *d != display {
            picker.update(|p, _| p.clear());
        }
    }
}

/// The padding was changed from the picker's bar: every picker takes it, and it's kept for
/// next time.
pub fn set_area_padding(points: f32) {
    let Some(hub) = get() else { return };
    for picker in &hub.pickers {
        picker.update(move |p, _| p.padding = points);
    }
    hub.root.update(move |s, _| crate::settings::change(s, |p| p.area_padding = points));
}

/// Return: capture the waiting selection, on whichever display it is.
pub fn confirm_pick() {
    let Some(hub) = get() else { return };
    for picker in &hub.pickers {
        picker.update(|p, _| p.confirm());
    }
}

/// Arrow keys: move the waiting selection.
pub fn nudge_pick(d: [f32; 2]) {
    let Some(hub) = get() else { return };
    for picker in &hub.pickers {
        picker.update(move |p, _| p.nudge(d));
    }
}

/// Switch every picker between dragging an area and clicking a window (Space, as in macOS).
pub fn toggle_window_mode() {
    let Some(hub) = get() else { return };
    // A scrolling capture has no window to switch to: there Space stops and starts its
    // scrolling by itself, once it runs.
    if PICKING_SCROLL.load(Ordering::Relaxed) {
        return set_autoscroll(!SCROLL_AUTO.load(Ordering::Relaxed));
    }
    for picker in &hub.pickers {
        picker.update(|p, _| p.toggle_window_mode());
    }
    // The displays are watched while an area is picked, not while a window is (see `start`).
    if PICKING_WINDOW.fetch_xor(true, Ordering::Relaxed) {
        watch_pick(SESSION.load(Ordering::Relaxed), Vec::new());
    } else {
        crate::watch::end_any();
    }
}

/// The window picker's answer.
pub fn finish_window(id: u32) {
    cancel_pick();
    worker("glimp.capture", move || match platform::capture_window(id) {
        Ok(shot) => deliver(shot),
        Err(err) => capture_failed(format!("Couldn't capture the window: {err}")),
    });
}

/// Open an image file in the editor (`--open`, or Open With in Finder).
pub fn open_image_at(path: std::path::PathBuf) {
    worker("glimp.open", move || match std::fs::read(&path).map_err(|e| e.to_string()).and_then(|bytes| platform::decode_image(&bytes)) {
        Ok(shot) => {
            let name = path.file_stem().map_or_else(|| "Image".to_string(), |n| n.to_string_lossy().into_owned());
            open_editor_titled(shot, name)
        }
        Err(err) => toast::show(toast::Kind::Error, format!("Couldn't open {}: {err}", path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned()))),
    });
}

/// The picker's answer: `area` in global points.
pub fn finish_pick(area: [f64; 4], mode: Mode) {
    hide_pickers();
    capture(area, mode);
}

fn capture(area: [f64; 4], mode: Mode) {
    let _ = mode;
    crate::trace::mark("capture begins");
    worker("glimp.capture", move || {
        // Out of the frame the pick has been watching, when there is one; a screenshot if not
        // (a fullscreen capture has no pick, and a stream can have stopped).
        let shot = match crate::watch::grab(area) {
            Some(shot) => {
                crate::trace::mark("  taken from the live frame");
                Ok(shot)
            }
            None => {
                crate::watch::end_any();
                crate::watch::settle(area);
                platform::capture_rect(area)
            }
        };
        crate::watch::end_any();
        match shot {
            Ok(shot) => deliver(shot),
            Err(err) => capture_failed(format!("Couldn't capture: {err}")),
        }
    });
}

/// The picker on `display` has an area to capture as it scrolls: `area`, in global points.
/// That picker stays up to mark the area and hold Done and Cancel, and from here on takes the
/// pointer only on its bar, so scrolling reaches what is under it. The others go.
pub fn begin_scroll(area: [f64; 4], display: [f64; 4]) {
    let Some(hub) = get() else { return };
    let session = SESSION.load(Ordering::Relaxed);
    let mut marking = None;
    for (picker, d) in hub.pickers.iter().zip(&hub.displays) {
        if *d == display && marking.is_none() {
            picker.set_input(OverlayInput::Regions);
            marking = Some(picker.clone());
        } else {
            picker.update(|p, _| p.reset());
            picker.hide();
        }
    }
    let Some(picker) = marking else { return cancel_pick() };
    SCROLL_ASKED.store(SCROLL_RUN, Ordering::Relaxed);
    SCROLL_AUTO.store(false, Ordering::Relaxed);
    SCROLL.store(session, Ordering::Relaxed);
    crate::trace::mark("scrolling capture begins");
    worker("glimp.scroll", move || scroll(session, area, picker));
}

/// Turns on or off the running scrolling capture doing the scrolling itself. Scrolling another
/// app's window is sending it input, which macOS allows only to apps given Accessibility
/// access; without it this asks for it and stays off.
pub fn set_autoscroll(on: bool) {
    let Some(hub) = get() else { return };
    if SCROLL.load(Ordering::Relaxed) == 0 {
        return;
    }
    let wanted = on;
    let on = wanted && platform::can_post_events();
    if wanted && !on {
        toast::show(toast::Kind::Error, "Allow Glimp under Accessibility in System Settings to scroll for you".into());
    }
    SCROLL_AUTO.store(on, Ordering::Relaxed);
    for picker in &hub.pickers {
        picker.update(move |p, _| {
            if let Some(scroll) = &mut p.scroll {
                scroll.auto = on;
            }
        });
    }
}

/// Done: the scrolling capture ends, and what it has is delivered.
pub fn finish_scroll() {
    SCROLL_ASKED.store(SCROLL_FINISH, Ordering::Relaxed);
}

/// Runs the scrolling capture of pick `session`: reads `area` frame by frame for as long as it
/// is wanted, joining each frame to the rest, and delivers the result. Runs on a worker.
fn scroll(session: u64, area: [f64; 4], picker: OverlayHandle<Picker>) {
    // The pick has usually been watching the displays; one left waiting a long time hasn't.
    if !crate::watch::active() {
        crate::watch::begin(session);
        // Not with a menu bar in the area, where the stream's own indicator would show.
        crate::watch::selection(area);
    }
    let mut stitcher: Option<crate::scroll::Stitcher> = None;
    let (mut seen, mut failed) = (0, 0);
    let mut settled = false;
    // What the picker was last told, and when.
    let mut told = (0.0, false, Instant::now());
    // Scrolling automatically: where, how far a time, when it last did, and when anything
    // last moved.
    let centre = (area[0] + area[2] / 2.0, area[1] + area[3] / 2.0);
    let step = (area[3] * AUTO_STEP).round().clamp(2.0, 12.0) as i32;
    let (mut auto, mut scrolled, mut moved) = (false, Instant::now(), Instant::now());
    let asked = loop {
        if SESSION.load(Ordering::Relaxed) != session {
            break SCROLL_CANCEL;
        }
        match SCROLL_ASKED.load(Ordering::Relaxed) {
            SCROLL_RUN => {}
            asked => break asked,
        }
        if SCROLL_AUTO.load(Ordering::Relaxed) {
            if !std::mem::replace(&mut auto, true) {
                // A scroll goes to what is under the pointer, which was last on the bar.
                platform::move_pointer(centre);
                moved = Instant::now();
            }
            if moved.elapsed() >= AUTO_END {
                break SCROLL_FINISH;
            }
            if scrolled.elapsed() >= AUTO_EVERY {
                scrolled = Instant::now();
                platform::scroll_down(centre, step);
            }
        } else {
            auto = false;
        }
        let frame = match crate::watch::fresh(area, &mut seen) {
            crate::watch::Fresh::New(shot) => shot,
            crate::watch::Fresh::Same => {
                std::thread::sleep(SCROLL_POLL);
                continue;
            }
            // No stream to read (the area takes in a menu bar, or the stream stopped):
            // screenshots, one after another. Slower, and the same result.
            crate::watch::Fresh::Gone => {
                if !std::mem::replace(&mut settled, true) {
                    crate::watch::end_any();
                    crate::watch::settle(area);
                }
                match platform::pooled(|| platform::capture_rect(area)) {
                    Ok(shot) => {
                        failed = 0;
                        shot
                    }
                    Err(err) => {
                        failed += 1;
                        if failed >= 5 {
                            SCROLL.store(0, Ordering::Relaxed);
                            if SESSION.load(Ordering::Relaxed) == session {
                                hide_pickers();
                            }
                            return capture_failed(format!("Couldn't capture: {err}"));
                        }
                        std::thread::sleep(Duration::from_millis(50));
                        continue;
                    }
                }
            }
        };
        let step = match &mut stitcher {
            Some(stitcher) => stitcher.push(&frame),
            None => {
                stitcher = Some(crate::scroll::Stitcher::new(&frame));
                crate::scroll::Step::Grew
            }
        };
        drop(frame);
        if step != crate::scroll::Step::Same {
            moved = Instant::now();
        }
        if step == crate::scroll::Step::Full {
            break SCROLL_FINISH;
        }
        // Tell the picker how far it has got: at once when it loses or finds its place, and
        // a few times a second as it grows.
        let height = stitcher.as_ref().map_or(0.0, crate::scroll::Stitcher::point_height);
        let lost = match step {
            crate::scroll::Step::Lost => true,
            crate::scroll::Step::Same => told.1,
            _ => false,
        };
        if lost != told.1 || (height != told.0 && told.2.elapsed() >= SCROLL_REPORT) {
            told = (height, lost, Instant::now());
            picker.update(move |p, _| {
                if let Some(scroll) = p.scroll.as_mut().filter(|_| p.session == session) {
                    (scroll.height, scroll.lost) = (height, lost);
                }
            });
        }
    };
    SCROLL.store(0, Ordering::Relaxed);
    crate::watch::end_any();
    if asked != SCROLL_FINISH {
        return;
    }
    // Unless another pick has begun since, and has the pickers.
    if SESSION.load(Ordering::Relaxed) == session {
        hide_pickers();
    }
    match stitcher {
        Some(stitcher) => {
            crate::trace::mark_with(|| format!("scrolling capture ends at {} rows", stitcher.rows()));
            deliver(stitcher.finish());
        }
        None => capture_failed("Couldn't capture: no frame arrived".into()),
    }
}

/// Runs `work` off the app thread, on one of Rune's task threads: they are kept between
/// tasks, so a capture doesn't wait for a thread to be made.
fn worker(name: &'static str, work: impl FnOnce() + Send + 'static) {
    if let Err(err) = rune::task::spawn(name, || platform::pooled(work)) {
        toast::show(toast::Kind::Error, format!("Couldn't start: {err}"));
    }
}

/// A capture failed. If that is because Screen Recording access was taken away while Glimp ran,
/// say so where it can be fixed; otherwise show `message`.
fn capture_failed(message: String) {
    if platform::capture_permission_lost() {
        if let Some(hub) = get() {
            hub.root.update(|s, _| s.permission = false);
            hub.root.open();
            hub.root.focus();
        }
    } else {
        toast::show(toast::Kind::Error, message);
    }
}

/// A finished capture: show it, then copy and save it, as the preferences say. Runs on a worker.
///
/// The thumbnail goes up first, made straight from the pixels, because it is what tells the
/// person the capture happened. Encoding follows on this thread while it is already on screen:
/// the PNG for the clipboard, and beside it on another thread the file's format when that
/// isn't PNG (HEIC and AVIF take tens of milliseconds).
fn deliver(shot: Shot) {
    let Some(hub) = get() else { return };
    crate::trace::mark_with(|| format!("captured {}×{}", shot.width, shot.height));
    let prefs = prefs();
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let quick = prefs.show_quick_access;
    if quick {
        let item = Item::new(id, shot.clone());
        hub.quick.update_urgent(move |q, tx| {
            q.push(item);
            // Not caused by input in the overlay, so ask for the card's entrance to animate.
            tx.animated();
        });
        hub.quick.show();
        if crate::trace::on() {
            hub.quick.after_presented(|_, outcome, _| crate::trace::mark_with(|| format!("thumbnail presented ({})", outcome.is_presented())));
        }
    }
    // A card has a file, so it can be dragged out: in the chosen folder when saving
    // automatically, otherwise in the cache until the user saves it. With neither a card nor
    // automatic saving there is nothing a file would be for.
    let (dir, saved) = if prefs.save_after_capture { (prefs.save_dir.clone(), true) } else { (platform::cache_dir(), false) };
    let wants_file = saved || quick;
    let file_is_png = prefs.format == shot::Format::Png;
    // The clipboard always gets PNG, and so does a card, to copy and to stand in for its pixels.
    let wants_png = prefs.copy_after_capture || quick || (wants_file && file_is_png);
    let written = std::thread::scope(|scope| {
        let other = (wants_file && !file_is_png).then(|| scope.spawn(|| shot.encode(prefs.format)));
        let png = match wants_png.then(|| shot.png()).transpose() {
            Ok(png) => png.map(Arc::new),
            Err(err) => {
                toast::show(toast::Kind::Error, format!("Couldn't encode the image: {err}"));
                return None;
            }
        };
        crate::trace::mark("encoded");
        if let Some(png) = &png {
            if prefs.copy_after_capture {
                let png = png.clone();
                hub.root.update(move |_, _| {
                    platform::copy_png(&png);
                });
            }
            if quick {
                let png = png.clone();
                hub.quick.update_if(move |q, _| {
                    q.encoded(id, png);
                    false
                });
            }
        }
        if !wants_file {
            return Some(false);
        }
        let path = shot::default_path(&dir, &prefs.file_prefix, prefs.format);
        let bytes = match other {
            Some(other) => other.join().unwrap_or_else(|_| Err("the encoder stopped".into())).map(std::borrow::Cow::Owned),
            None => png.as_deref().map(|png| std::borrow::Cow::Borrowed(png.as_slice())).ok_or_else(|| "nothing was encoded".to_string()),
        };
        let written = bytes.map_err(std::io::Error::other).and_then(|bytes| std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&path, bytes)));
        crate::trace::mark("written");
        match written {
            Ok(()) => {
                if quick {
                    hub.quick.update_if(move |q, _| {
                        q.written(id, path, saved);
                        false
                    });
                }
                Some(saved)
            }
            Err(err) => {
                toast::show(toast::Kind::Error, format!("Couldn't save to {}: {err}", dir.display()));
                Some(false)
            }
        }
    });
    drop(shot);
    if quick {
        // The card's own copy of the pixels goes once it has had its moment to be annotated.
        let _ = rune::task::spawn_after("glimp.release-pixels", crate::quick::KEEP_PIXELS, move || {
            if let Some(hub) = get() {
                hub.quick.update_if(move |q, _| {
                    q.release_pixels(id);
                    false
                });
            }
        });
    } else if prefs.copy_after_capture && written.is_some() {
        toast::show(toast::Kind::Done, "Copied to clipboard".into());
    } else if written == Some(true) {
        toast::show(toast::Kind::Done, "Saved".into());
    }
    // The thumbnail's window may be new: have it in the listing for the next capture. A little
    // later, once the window is up and at its level, so the listing has it as it will be.
    let _ = rune::task::spawn_after("glimp.relist", Duration::from_millis(400), || {
        let _ = platform::refresh_listing();
    });
}

/// Hide the quick-access overlay once its last card is gone. Called from the overlay's thread.
pub fn quick_emptied() {
    if let Some(hub) = get() {
        let quick = hub.quick.clone();
        // Let the last card's exit transition finish first.
        let _ = rune::task::spawn_after("glimp.quick-hide", Duration::from_millis(280), move || {
            quick.update_if(move |q, _| {
                if q.items.is_empty() {
                    if let Some(hub) = get() {
                        hub.quick.hide();
                    }
                }
                false
            });
        });
    }
}

/// Open `shot` in the annotation editor, sized to it.
pub fn open_editor(shot: Shot) {
    open_editor_titled(shot, format!("Capture {}", platform::clock_time()));
}

/// Open `shot` in the editor with the window titled `title` (HIG › Toolbars: a concise title
/// that says what the window holds, never the app's name).
pub fn open_editor_titled(shot: Shot, title: String) {
    let Some(hub) = get() else { return };
    let size = editor::window_size_for(shot.point_size());
    // While the editor is open Glimp is an ordinary app, with a Dock icon and a menu bar, so
    // every toolbar command also has a menu command.
    hub.root.set_dock_icon(true);
    hub.editor.open();
    hub.editor.update(move |e, tx| {
        tx.set_title(title.clone());
        e.load_titled(shot, title);
        tx.resize_window(size);
    });
    hub.editor.focus();
}

/// The editor closed: back to living in the menu bar alone.
pub fn editor_closed() {
    if let Some(hub) = get() {
        hub.root.set_dock_icon(false);
    }
}

pub fn open_settings() {
    if let Some(hub) = get() {
        hub.root.open();
        // Titled after the pane it reopens on (HIG › Settings).
        hub.root.update(|s, tx| {
            let pane = s.pane;
            crate::settings::show_pane(s, pane, tx);
        });
        hub.root.focus();
    }
}

pub fn quit() {
    if let Some(hub) = get() {
        hub.root.quit();
    }
}
