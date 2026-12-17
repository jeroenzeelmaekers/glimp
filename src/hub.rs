use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use rune::{AppHandle, OverlayHandle, OverlayInput, Shortcut, ShortcutError, ShortcutId};

use crate::capture::Mode;
use crate::capture::file;
use crate::capture::shot::{Format, Shot};
use crate::editor::{self, Editor};
use crate::picker::Picker;
use crate::platform;
use crate::prefs::Prefs;
use crate::settings::Root;
use crate::surfaces::quick::{Item, Quick};
use crate::surfaces::toast::{self, Toast};

pub mod window;

pub struct Hub {
    pub root: AppHandle<Root>,
    pub editor: AppHandle<Editor>,
    pub pickers: Vec<OverlayHandle<Picker>>,
    pub quick: OverlayHandle<Quick>,
    pub toast: OverlayHandle<Toast>,
    pub displays: Vec<[f64; 4]>,
    pub prefs: Arc<Mutex<Prefs>>,
    pub shortcuts: Mutex<Vec<(Mode, ShortcutId)>>,
}

fn register(hub: &Hub, mode: Mode, shortcut: Shortcut) -> Result<ShortcutId, ShortcutError> {
    hub.root.register_shortcut_named(
        shortcut,
        format!("glimp.{mode:?}").to_lowercase(),
        mode.title(),
        move |_, _| start(mode),
    )
}

pub fn register_shortcuts() -> Vec<(Mode, ShortcutError)> {
    let Some(hub) = get() else { return Vec::new() };
    let prefs = prefs();
    let mut failed = Vec::new();
    let mut ids = hub.shortcuts.lock().unwrap_or_else(|e| e.into_inner());
    for mode in Mode::SHORTCUT_ORDER {
        let Ok(shortcut) = prefs.shortcut(mode).parse::<Shortcut>() else {
            continue;
        };
        match register(hub, mode, shortcut) {
            Ok(id) => ids.push((mode, id)),
            Err(err) => failed.push((mode, err)),
        }
    }
    failed
}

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
const WATCH_LIMIT: Duration = Duration::from_secs(30);
static SESSION: AtomicU64 = AtomicU64::new(0);
static PICKING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static PICKING_WINDOW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static PICKING_SCROLL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static SCROLL: AtomicU64 = AtomicU64::new(0);
static SCROLL_ASKED: AtomicU8 = AtomicU8::new(SCROLL_RUN);
const SCROLL_RUN: u8 = 0;
const SCROLL_FINISH: u8 = 1;
const SCROLL_CANCEL: u8 = 2;
const SCROLL_POLL: Duration = Duration::from_millis(4);
const SCROLL_REPORT: Duration = Duration::from_millis(80);
static STAMP: Mutex<Option<([[f32; 2]; 2], String)>> = Mutex::new(None);
static FROZEN: Mutex<Vec<([f64; 4], Arc<Shot>)>> = Mutex::new(Vec::new());
static SCROLL_AUTO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
const AUTO_EVERY: Duration = Duration::from_millis(16);
const AUTO_STEP: f64 = 0.008;
const AUTO_END: Duration = Duration::from_millis(900);
static TIMER: AtomicU64 = AtomicU64::new(0);
const TICK: Duration = Duration::from_secs(1);

pub fn install(hub: Hub) {
    HUB.set(hub).ok();
}

pub fn get() -> Option<&'static Hub> {
    HUB.get()
}

pub fn prefs() -> Prefs {
    get()
        .map(|h| h.prefs.lock().unwrap_or_else(|e| e.into_inner()).clone())
        .unwrap_or_default()
}

pub fn toast_done(text: String) {
    toast::show(toast::Kind::Done, text);
}

pub fn toast_error(text: String) {
    toast::show(toast::Kind::Error, text);
}

static CLIPBOARD_SHORTCUT: Mutex<Option<ShortcutId>> = Mutex::new(None);

fn register_clipboard(hub: &Hub, shortcut: Shortcut) -> Result<ShortcutId, ShortcutError> {
    hub.root.register_shortcut_named(
        shortcut,
        "glimp.clipboard".to_string(),
        "Open clipboard image",
        |_, _| open_clipboard(),
    )
}

pub fn register_clipboard_shortcut() -> Option<ShortcutError> {
    let hub = get()?;
    let shortcut = prefs().shortcut_clipboard.parse::<Shortcut>().ok()?;
    match register_clipboard(hub, shortcut) {
        Ok(id) => {
            *CLIPBOARD_SHORTCUT.lock().unwrap_or_else(|e| e.into_inner()) = Some(id);
            None
        }
        Err(err) => Some(err),
    }
}

pub fn set_clipboard_shortcut(next: Option<&Shortcut>) -> Result<(), ShortcutError> {
    let Some(hub) = get() else { return Ok(()) };
    let new_id = next
        .map(|shortcut| register_clipboard(hub, shortcut.clone()))
        .transpose()?;
    let old = std::mem::replace(
        &mut *CLIPBOARD_SHORTCUT.lock().unwrap_or_else(|e| e.into_inner()),
        new_id,
    );
    if let Some(old) = old {
        let _ = hub.root.unregister_shortcut(old);
    }
    Ok(())
}

pub fn open_clipboard() {
    match platform::clipboard_image() {
        Some(platform::ClipboardImage::File(path)) => open_image_at(path),
        Some(platform::ClipboardImage::Bytes(bytes)) => {
            worker("glimp.clipboard", move || match platform::image::decode_image(&bytes) {
                Ok(shot) => open_editor_titled(shot, "Clipboard".into()),
                Err(err) => toast_error(format!("Couldn't open the clipboard image: {err}")),
            })
        }
        None => toast_error("The clipboard holds no image".into()),
    }
}

pub fn shortcuts_changed(prefs: &Prefs) {
    crate::surfaces::tray::refresh(prefs);
}

pub fn history_changed() {
    crate::surfaces::tray::refresh(&prefs());
}

pub fn start(mode: Mode) {
    let Some(hub) = get() else { return };
    crate::diag::trace::mark_with(|| format!("start {mode:?}"));
    if !platform::permission::has_capture_permission() {
        if !platform::permission::request_capture_permission() {
            hub.root.update(|s, _| s.permission = false);
            hub.root.open();
            hub.root.focus();
        }
        return;
    }
    if SCROLL.load(Ordering::Relaxed) != 0 {
        cancel_pick();
    }
    TIMER.store(0, Ordering::Relaxed);
    platform::desktop::hide_icons(prefs().hide_desktop_icons);
    match mode {
        Mode::Fullscreen => {
            let point = platform::pointer::pointer_location();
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
        Mode::Area | Mode::Region | Mode::Window | Mode::Scrolling | Mode::Text | Mode::Colour | Mode::Ruler => {
            let windows = platform::screen::window_list();
            let region = matches!(mode, Mode::Region | Mode::Scrolling);
            let (snap, adjust, padding) = {
                let p = prefs();
                ((region || mode == Mode::Ruler) && p.snap_area, region, p.area_padding)
            };
            let (magnifier, crosshair, freeze) = {
                let p = prefs();
                (p.magnifier, p.crosshair, p.freeze_screen && mode != Mode::Scrolling)
            };
            let stills = if freeze {
                freeze_displays(&hub.displays)
            } else {
                Vec::new()
            };
            let lock = if region {
                crate::picker::Lock::parse(&prefs().area_lock)
            } else {
                crate::picker::Lock::Free
            };
            let session = SESSION.fetch_add(1, Ordering::Relaxed) + 1;
            PICKING.store(true, Ordering::Relaxed);
            PICKING_WINDOW.store(mode == Mode::Window, Ordering::Relaxed);
            PICKING_SCROLL.store(mode == Mode::Scrolling, Ordering::Relaxed);
            for (i, (picker, display)) in hub.pickers.iter().zip(&hub.displays).enumerate() {
                let local = crate::picker::windows_on(&windows, *display);
                let still = stills.get(i).cloned().flatten();
                picker.update_urgent(move |p, _| {
                    p.begin(mode, local);
                    (p.snap, p.adjust, p.padding, p.session) = (snap, adjust, padding, session);
                    (p.magnifier, p.crosshair, p.still) = (magnifier, crosshair, still);
                    p.lock = lock;
                });
                picker.show();
                if crate::diag::trace::on() {
                    picker.after_presented(|_, outcome, _| {
                        crate::diag::trace::mark_with(|| format!("picker presented ({})", outcome.is_presented()))
                    });
                }
            }
            if let Some(first) = hub.pickers.first() {
                first.request_keys();
            }
            crate::diag::trace::mark("  pickers asked to show");
            if magnifier && !freeze {
                still_for_magnifier(session);
            }
            if mode == Mode::Window {
                return;
            }
            let pickers: Vec<_> = if snap {
                hub.pickers.iter().cloned().zip(hub.displays.iter().copied()).collect()
            } else {
                Vec::new()
            };
            watch_pick(session, pickers);
        }
        Mode::Previous => match prefs().last_area {
            Some(area) => capture(area, mode),
            None => toast_error("Capture an area or region first, then it can be captured again".into()),
        },
        Mode::Timed => count_down(hub, prefs().timer_delay.max(1)),
    }
}

fn freeze_displays(displays: &[[f64; 4]]) -> Vec<Option<crate::picker::precision::Still>> {
    let shots: Vec<Option<Arc<Shot>>> = displays
        .iter()
        .map(|d| {
            platform::pooled(|| platform::screen::capture_rect(*d))
                .ok()
                .map(Arc::new)
        })
        .collect();
    *FROZEN.lock().unwrap_or_else(|e| e.into_inner()) = displays
        .iter()
        .zip(&shots)
        .filter_map(|(d, shot)| Some((*d, shot.clone()?)))
        .collect();
    shots
        .into_iter()
        .map(|shot| shot.map(|shot| crate::picker::precision::Still::new(shot, true)))
        .collect()
}

fn still_for_magnifier(session: u64) {
    let Some(hub) = get() else { return };
    let targets: Vec<_> = hub.pickers.iter().cloned().zip(hub.displays.iter().copied()).collect();
    worker("glimp.magnifier", move || {
        for (picker, display) in targets {
            if SESSION.load(Ordering::Relaxed) != session {
                return;
            }
            if let Ok(shot) = platform::screen::capture_rect(display) {
                let still = crate::picker::precision::Still::new(Arc::new(shot), false);
                picker.update(move |p, _| {
                    if p.session == session {
                        p.still = Some(still);
                    }
                });
            }
        }
    });
}

fn frozen_part(area: [f64; 4]) -> Option<Shot> {
    let frozen = std::mem::take(&mut *FROZEN.lock().unwrap_or_else(|e| e.into_inner()));
    let centre = (area[0] + area[2] / 2.0, area[1] + area[3] / 2.0);
    frozen
        .iter()
        .find(|(d, _)| centre.0 >= d[0] && centre.0 < d[0] + d[2] && centre.1 >= d[1] && centre.1 < d[1] + d[3])
        .and_then(|(d, shot)| shot.crop_points([d[0], d[1]], area))
}

pub fn set_area_lock(lock: crate::picker::Lock) {
    let Some(hub) = get() else { return };
    for picker in &hub.pickers {
        picker.update(move |p, _| p.lock = lock);
    }
    hub.root
        .update(move |s, _| crate::settings::change(s, |p| p.area_lock = lock.id()));
}

fn remember_area(area: [f64; 4]) {
    let Some(hub) = get() else { return };
    hub.root
        .update(move |s, _| crate::settings::change(s, |p| p.last_area = Some(area)));
}

fn count_down(hub: &Hub, seconds: u32) {
    let session = SESSION.fetch_add(1, Ordering::Relaxed) + 1;
    TIMER.store(session, Ordering::Relaxed);
    PICKING.store(false, Ordering::Relaxed);
    crate::capture::watch::end_any();
    for picker in &hub.pickers {
        picker.update_urgent(move |p, _| {
            p.reset();
            (p.session, p.countdown) = (session, Some(seconds));
        });
        picker.set_input(OverlayInput::Regions);
        picker.show();
    }
    if let Some(first) = hub.pickers.first() {
        first.request_keys();
    }
    tick(session, seconds);
}

fn tick(session: u64, left: u32) {
    let _ = rune::task::spawn_after("glimp.timer", TICK, move || {
        let Some(hub) = get() else { return };
        if TIMER.load(Ordering::Relaxed) != session {
            return;
        }
        if left > 1 {
            for picker in &hub.pickers {
                picker.update(move |p, _| {
                    if p.session == session {
                        p.countdown = Some(left - 1);
                    }
                });
            }
            return tick(session, left - 1);
        }
        TIMER.store(0, Ordering::Relaxed);
        hide_pickers();
        start(Mode::Fullscreen);
    });
}

fn watch_pick(session: u64, snapping: Vec<(OverlayHandle<Picker>, [f64; 4])>) {
    let _ = rune::task::spawn_after("glimp.watch-limit", WATCH_LIMIT, move || {
        if SCROLL.load(Ordering::Relaxed) != session {
            crate::capture::watch::end(session);
        }
    });
    worker("glimp.pick", move || {
        crate::capture::watch::begin(session);
        for (picker, display) in snapping {
            if SESSION.load(Ordering::Relaxed) != session {
                break;
            }
            let map = match crate::capture::watch::luma(display, Duration::from_millis(600)) {
                Some((w, h, scale, luma)) => Some(crate::picker::snap::EdgeMap::from_luma(w, h, scale, luma)),
                None => platform::screen::capture_rect(display)
                    .ok()
                    .map(|shot| crate::picker::snap::EdgeMap::from_shot(&shot)),
            };
            if let Some(map) = map.map(Arc::new) {
                crate::diag::trace::mark("  edge map ready");
                picker.update(move |p, _| {
                    if p.session == session {
                        p.edges = Some(map);
                    }
                });
            }
        }
        if SESSION.load(Ordering::Relaxed) != session
            || !PICKING.load(Ordering::Relaxed)
            || PICKING_WINDOW.load(Ordering::Relaxed)
        {
            crate::capture::watch::end(session);
        }
    });
}

fn hide_pickers() {
    let Some(hub) = get() else { return };
    FROZEN.lock().unwrap_or_else(|e| e.into_inner()).clear();
    PICKING.store(false, Ordering::Relaxed);
    for picker in &hub.pickers {
        picker.update(|p, _| p.reset());
        picker.set_input(OverlayInput::All);
        picker.hide();
    }
}

pub fn cancel_pick() {
    TIMER.store(0, Ordering::Relaxed);
    SCROLL_ASKED.store(SCROLL_CANCEL, Ordering::Relaxed);
    hide_pickers();
    crate::capture::watch::end_any();
}

pub fn picker_started(display: [f64; 4]) {
    let Some(hub) = get() else { return };
    for (picker, d) in hub.pickers.iter().zip(&hub.displays) {
        if *d != display {
            picker.update(|p, _| p.clear());
        }
    }
}

pub fn set_area_padding(points: f32) {
    let Some(hub) = get() else { return };
    for picker in &hub.pickers {
        picker.update(move |p, _| p.padding = points);
    }
    hub.root
        .update(move |s, _| crate::settings::change(s, |p| p.area_padding = points));
}

pub fn confirm_pick() {
    let Some(hub) = get() else { return };
    for picker in &hub.pickers {
        picker.update(|p, _| p.confirm());
    }
}

pub fn nudge_pick(d: [f32; 2]) {
    let Some(hub) = get() else { return };
    for picker in &hub.pickers {
        picker.update(move |p, _| p.nudge(d));
    }
}

pub fn toggle_window_mode() {
    let Some(hub) = get() else { return };
    if PICKING_SCROLL.load(Ordering::Relaxed) {
        return set_autoscroll(!SCROLL_AUTO.load(Ordering::Relaxed));
    }
    for picker in &hub.pickers {
        picker.update(|p, _| p.toggle_window_mode());
    }
    if PICKING_WINDOW.fetch_xor(true, Ordering::Relaxed) {
        watch_pick(SESSION.load(Ordering::Relaxed), Vec::new());
    } else {
        crate::capture::watch::end_any();
    }
}

pub fn finish_window(id: u32) {
    cancel_pick();
    let look = window::Look::from(&prefs());
    worker("glimp.capture", move || match look.capture(id) {
        Ok(shot) => deliver(shot),
        Err(err) => capture_failed(format!("Couldn't capture the window: {err}")),
    });
}

pub fn open_image_at(path: std::path::PathBuf) {
    worker("glimp.open", move || {
        match std::fs::read(&path)
            .map_err(|e| e.to_string())
            .and_then(|bytes| editor::project::read_any(&bytes))
        {
            Ok((shot, doc)) => {
                let name = path
                    .file_stem()
                    .map_or_else(|| "Image".to_string(), |n| n.to_string_lossy().into_owned());
                open_editor_titled(shot, name);
                if let (Some(doc), Some(hub)) = (doc, get()) {
                    hub.editor.update(move |e, _| e.restore_doc(doc));
                }
            }
            Err(err) => toast::show(
                toast::Kind::Error,
                format!(
                    "Couldn't open {}: {err}",
                    path.file_name()
                        .map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned())
                ),
            ),
        }
    });
}

pub fn finish_pick(area: [f64; 4], mode: Mode) {
    let frozen = frozen_part(area);
    hide_pickers();
    remember_area(area);
    match frozen {
        Some(shot) => {
            crate::capture::watch::end_any();
            worker("glimp.capture", move || captured(shot, mode));
        }
        None => capture(area, mode),
    }
}

fn capture(area: [f64; 4], mode: Mode) {
    crate::diag::trace::mark("capture begins");
    worker("glimp.capture", move || {
        let shot = match crate::capture::watch::grab(area) {
            Some(shot) => {
                crate::diag::trace::mark("  taken from the live frame");
                Ok(shot)
            }
            None => {
                crate::capture::watch::end_any();
                crate::capture::watch::settle(area);
                platform::screen::capture_rect(area)
            }
        };
        crate::capture::watch::end_any();
        match shot {
            Ok(shot) => captured(shot, mode),
            Err(err) => capture_failed(format!("Couldn't capture: {err}")),
        }
    });
}

fn captured(shot: Shot, mode: Mode) {
    match mode {
        Mode::Text => read_text(&shot),
        Mode::Colour => copy_colour(&shot),
        Mode::Ruler => stamp(shot),
        _ => deliver(shot),
    }
}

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
    crate::diag::trace::mark("scrolling capture begins");
    worker("glimp.scroll", move || scroll(session, area, picker));
}

pub fn set_autoscroll(on: bool) {
    let Some(hub) = get() else { return };
    if SCROLL.load(Ordering::Relaxed) == 0 {
        return;
    }
    let wanted = on;
    let on = wanted && platform::permission::can_post_events();
    if wanted && !on {
        toast::show(
            toast::Kind::Error,
            "Allow Glimp under Accessibility in System Settings to scroll for you".into(),
        );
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

pub fn finish_scroll() {
    SCROLL_ASKED.store(SCROLL_FINISH, Ordering::Relaxed);
}

fn scroll(session: u64, area: [f64; 4], picker: OverlayHandle<Picker>) {
    if !crate::capture::watch::active() {
        crate::capture::watch::begin(session);
        crate::capture::watch::selection(area);
    }
    let mut stitcher: Option<crate::capture::scroll::Stitcher> = None;
    let (mut seen, mut failed) = (0, 0);
    let mut settled = false;
    let mut told = (0.0, false, Instant::now());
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
                platform::pointer::move_pointer(centre);
                moved = Instant::now();
            }
            if moved.elapsed() >= AUTO_END {
                break SCROLL_FINISH;
            }
            if scrolled.elapsed() >= AUTO_EVERY {
                scrolled = Instant::now();
                platform::pointer::scroll_down(centre, step);
            }
        } else {
            auto = false;
        }
        let frame = match crate::capture::watch::fresh(area, &mut seen) {
            crate::capture::watch::Fresh::New(shot) => shot,
            crate::capture::watch::Fresh::Same => {
                std::thread::sleep(SCROLL_POLL);
                continue;
            }
            crate::capture::watch::Fresh::Gone => {
                if !std::mem::replace(&mut settled, true) {
                    crate::capture::watch::end_any();
                    crate::capture::watch::settle(area);
                }
                match platform::pooled(|| platform::screen::capture_rect(area)) {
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
                stitcher = Some(crate::capture::scroll::Stitcher::new(&frame));
                crate::capture::scroll::Step::Grew
            }
        };
        drop(frame);
        if step != crate::capture::scroll::Step::Same {
            moved = Instant::now();
        }
        if step == crate::capture::scroll::Step::Full {
            break SCROLL_FINISH;
        }
        let height = stitcher
            .as_ref()
            .map_or(0.0, crate::capture::scroll::Stitcher::point_height);
        let lost = match step {
            crate::capture::scroll::Step::Lost => true,
            crate::capture::scroll::Step::Same => told.1,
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
    crate::capture::watch::end_any();
    if asked != SCROLL_FINISH {
        return;
    }
    if SESSION.load(Ordering::Relaxed) == session {
        hide_pickers();
    }
    match stitcher {
        Some(stitcher) => {
            crate::diag::trace::mark_with(|| format!("scrolling capture ends at {} rows", stitcher.rows()));
            deliver(stitcher.finish());
        }
        None => capture_failed("Couldn't capture: no frame arrived".into()),
    }
}

fn worker(name: &'static str, work: impl FnOnce() + Send + 'static) {
    if let Err(err) = rune::task::spawn(name, || platform::pooled(work)) {
        toast::show(toast::Kind::Error, format!("Couldn't start: {err}"));
    }
}

fn capture_failed(message: String) {
    if platform::permission::capture_permission_lost() {
        if let Some(hub) = get() {
            hub.root.update(|s, _| s.permission = false);
            hub.root.open();
            hub.root.focus();
        }
    } else {
        toast::show(toast::Kind::Error, message);
    }
}

fn read_text(shot: &Shot) {
    let text = match platform::text::read(shot) {
        Ok(found) => found.text(),
        Err(err) => return toast_error(format!("Couldn't read the text: {err}")),
    };
    if text.is_empty() {
        return toast_error("No text or code found in the area".into());
    }
    let lines = text.lines().count();
    if let Some(hub) = get() {
        hub.root.update(move |_, _| {
            platform::copy_text(&text);
        });
    }
    toast_done(if lines == 1 {
        "Copied the text".into()
    } else {
        format!("Copied {lines} lines of text")
    });
}

fn copy_colour(shot: &Shot) {
    let hex = crate::capture::colour::hex(crate::capture::colour::average(shot));
    let Some(hub) = get() else { return };
    let copied = hex.clone();
    hub.root.update(move |_, _| {
        platform::copy_text(&copied);
    });
    toast_done(format!("Copied {hex}"));
}

pub fn stamp_ruler(area: [f64; 4], line: [[f32; 2]; 2], label: String) {
    *STAMP.lock().unwrap_or_else(|e| e.into_inner()) = Some((line, label));
    finish_pick(area, Mode::Ruler);
}

pub fn copy_measurement(label: String) {
    cancel_pick();
    let Some(hub) = get() else { return };
    let copied = label.clone();
    hub.root.update(move |_, _| {
        platform::copy_text(&copied);
    });
    toast_done(format!("Copied {label}"));
}

fn stamp(shot: Shot) {
    let Some((line, label)) = STAMP.lock().unwrap_or_else(|e| e.into_inner()).take() else {
        return deliver(shot);
    };
    let Some(hub) = get() else { return };
    let kept = crate::history::reserve();
    crate::history::record(shot.clone(), kept.clone());
    open_editor(shot);
    hub.editor.update(move |e, _| {
        for ann in measurement_marks(line, label) {
            e.place(ann);
        }
        e.history = kept;
    });
}

fn measurement_marks([a, b]: [[f32; 2]; 2], label: String) -> [editor::annot::Annotation; 2] {
    use editor::annot::{Annotation, Look, PALETTE, Tool, WIDTHS};
    let color = PALETTE[0].1;
    let mut line = Annotation::new(Tool::Line, a, color, WIDTHS[0]);
    line.b = b;
    let horizontal = a[1] == b[1];
    let at = if horizontal {
        [a[0].min(b[0]) + 4.0, a[1] + 8.0]
    } else {
        [a[0] + 8.0, a[1].min(b[1]) + 4.0]
    };
    let mut tag = Annotation::new(Tool::Text, at, color, WIDTHS[0]);
    tag.text = label;
    tag.look = Look::Label;
    [line, tag]
}

fn deliver(shot: Shot) {
    let Some(hub) = get() else { return };
    crate::diag::trace::mark_with(|| format!("captured {}×{}", shot.width, shot.height));
    let prefs = prefs();
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let quick = prefs.show_quick_access;
    let kept = crate::history::reserve();
    if quick {
        let mut item = Item::new(id, shot.clone());
        item.history = kept.clone();
        hub.quick.update_urgent(move |q, tx| {
            q.push(item);
            tx.animated();
        });
        hub.quick.show();
        crate::surfaces::quick::close_after(id, prefs.thumbnail_close_after);
        if crate::diag::trace::on() {
            hub.quick.after_presented(|_, outcome, _| {
                crate::diag::trace::mark_with(|| format!("thumbnail presented ({})", outcome.is_presented()))
            });
        }
    }
    let (dir, saved) = if prefs.save_after_capture {
        (prefs.save_dir.clone(), true)
    } else {
        (platform::paths::cache_dir(), false)
    };
    let wants_file = saved || quick;
    let file_is_png = prefs.format == Format::Png;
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
        crate::diag::trace::mark("encoded");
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
        let path = file::default_path(&dir, &prefs.file_prefix, prefs.format);
        let bytes = match other {
            Some(other) => other
                .join()
                .unwrap_or_else(|_| Err("the encoder stopped".into()))
                .map(std::borrow::Cow::Owned),
            None => png
                .as_deref()
                .map(|png| std::borrow::Cow::Borrowed(png.as_slice()))
                .ok_or_else(|| "nothing was encoded".to_string()),
        };
        let written = bytes
            .map_err(std::io::Error::other)
            .and_then(|bytes| std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&path, bytes)));
        crate::diag::trace::mark("written");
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
    crate::history::record(shot, kept);
    if quick {
        let _ = rune::task::spawn_after("glimp.release-pixels", crate::surfaces::quick::KEEP_PIXELS, move || {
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
    let _ = rune::task::spawn_after("glimp.relist", Duration::from_millis(400), || {
        let _ = platform::screen::refresh_listing();
    });
}

pub fn quick_emptied() {
    if let Some(hub) = get() {
        let quick = hub.quick.clone();
        let _ = rune::task::spawn_after("glimp.quick-hide", Duration::from_millis(280), move || {
            quick.update_if(move |q, _| {
                if q.items.is_empty()
                    && let Some(hub) = get()
                {
                    hub.quick.hide();
                }
                false
            });
        });
    }
}

pub fn pin(shot: Shot) {
    if let Some(hub) = get() {
        hub.root.update(move |_, _| crate::surfaces::pin::open(shot));
    }
}

pub fn open_editor(shot: Shot) {
    open_editor_titled(shot, format!("Capture {}", platform::clock_time()));
}

pub fn open_editor_titled(shot: Shot, title: String) {
    let Some(hub) = get() else { return };
    let size = editor::window_size_for(shot.point_size());
    hub.root.set_dock_icon(true);
    hub.editor.open();
    hub.editor.update(move |e, tx| {
        tx.set_title(title.clone());
        crate::history::keep(e);
        e.load_titled(shot, title);
        tx.resize_window(size);
    });
    hub.editor.focus();
}

pub fn editor_closed() {
    if let Some(hub) = get() {
        hub.root.set_dock_icon(false);
    }
}

pub fn open_settings() {
    if let Some(hub) = get() {
        hub.root.open();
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

#[cfg(test)]
mod tests {
    #[test]
    fn a_stamped_measurement_is_a_line_and_its_label_beside_it() {
        let [line, tag] = super::measurement_marks([[32.0, 40.0], [232.0, 40.0]], "200 pt".into());
        assert_eq!((line.a, line.b), ([32.0, 40.0], [232.0, 40.0]));
        assert_eq!(tag.text, "200 pt");
        assert!(tag.a[1] > 40.0, "below a horizontal line");
        let [_, tag] = super::measurement_marks([[40.0, 32.0], [40.0, 132.0]], "100 pt".into());
        assert!(tag.a[0] > 40.0, "beside a vertical line");
    }

    #[test]
    fn the_text_in_a_capture_is_read_on_the_device() {
        let shot = crate::editor::render_demo().expect("the demo renders");
        let found = crate::platform::text::read(&shot).expect("Vision runs");
        assert!(
            found.text().to_lowercase().contains("ship"),
            "the demo's text annotation is read: {found:?}"
        );
    }
}
