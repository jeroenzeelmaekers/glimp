//! Glimp: a menu bar screenshot tool for macOS, built with Rune.

mod capture;
mod diag;
mod editor;
mod hub;
mod picker;
mod platform;
mod prefs;
mod settings;
mod surfaces;
mod ui;

use std::sync::{Arc, Mutex};

use rune::{
    Align, App, AppSpec, DisplayTarget, KeyPolicy, OverlayInput, OverlayLevel, OverlayOptions, OverlayPlacement, OverlaySpec, RunOptions,
    MenuItem, ScreenEdge, Titlebar, WindowOptions, WindowSpec,
};

use diag::{bench, trace};
use capture::Mode;
use hub::Hub;
use picker::{Picker, snap};
use surfaces::quick::{self, Quick};
use surfaces::toast::{self, Toast};
use surfaces::tray;

/// Whether this run is one of Rune's headless tooling modes, which must not touch the menu bar.
fn headless() -> bool {
    std::env::args().any(|a| {
        matches!(
            a.as_str(),
            "--snap" | "--tree" | "--script" | "--list-scenes" | "--list-windows" | "--trace" | "--strip" | "--video" | "--html" | "--desktop"
        )
    })
}

/// `glimp --self-test out.png`: checks the capture pipeline without any UI. Prints the
/// permission state, captures the top-left of the main display to `out.png`, and captures the
/// front window.
fn self_test(out: &str) -> i32 {
    let granted = platform::permission::has_capture_permission();
    println!("screen recording permission: {}", if granted { "granted" } else { "not granted" });
    if !granted {
        println!("grant it in System Settings › Privacy & Security › Screen & System Audio Recording");
        return 2;
    }
    let started = std::time::Instant::now();
    match platform::screen::capture_rect([0.0, 0.0, 640.0, 400.0]) {
        Ok(shot) => {
            println!("captured {}×{} px at {}× in {:.0?}", shot.width, shot.height, shot.scale, started.elapsed());
            if let Err(err) = shot.save_png(std::path::Path::new(out)) {
                println!("save failed: {err}");
                return 1;
            }
            println!("saved {out}");
            // The front-most ordinary window, captured on its own.
            match platform::screen::window_list().first().map(|w| platform::screen::capture_window(w.id)) {
                Some(Ok(window)) => println!("captured the front window: {}×{} px", window.width, window.height),
                Some(Err(err)) => {
                    println!("window capture failed: {err}");
                    return 1;
                }
                None => println!("no windows on screen to capture"),
            }
            0
        }
        Err(err) => {
            println!("capture failed: {err}");
            1
        }
    }
}

fn main() {
    trace::init();
    let args: Vec<String> = std::env::args().collect();
    if let Some(at) = args.iter().position(|a| a == "--bench") {
        std::process::exit(bench::run(args.get(at + 1).map(String::as_str)));
    }
    if let Some(at) = args.iter().position(|a| a == "--self-test") {
        let out = args.get(at + 1).map_or("glimp-self-test.png", String::as_str);
        std::process::exit(self_test(out));
    }
    if let Some(at) = args.iter().position(|a| a == "--render-demo") {
        // Flattens the editor's demo session to a PNG: checks the export path without a screen.
        let out = args.get(at + 1).map_or("glimp-demo.png", String::as_str);
        let demo = if args.iter().any(|a| a == "--backdrop") { editor::render_demo_backdrop() } else { editor::render_demo() };
        let result = demo.and_then(|shot| shot.save_png(std::path::Path::new(out)));
        if let Err(err) = &result {
            eprintln!("glimp: {err}");
        }
        std::process::exit(i32::from(result.is_err()));
    }
    rune::prewarm_gpu();
    let headless = headless();
    rune::run_windows_with(RunOptions { accessory: true }, move |displays| {
        let prefs = prefs::Prefs::load();
        let spec = AppSpec::<settings::Root> {
            families: ("System Font", "ui-monospace"),
            scenes: &[
                ("no-permission", |s| (s.permission, s.pane) = (false, settings::Pane::General)),
                ("granted", |s| (s.permission, s.pane) = (true, settings::Pane::General)),
                ("saving", |s| (s.permission, s.pane) = (true, settings::Pane::Saving)),
                ("shortcuts", |s| (s.permission, s.pane) = (true, settings::Pane::Shortcuts)),
            ],
            ..AppSpec::new("Glimp Settings", settings::SIZE, settings::init, settings::view)
        };
        // The settings window draws its own title bar to hold the panes, and takes each pane's
        // height. It can't be resized, so its zoom button is dimmed (HIG › Settings).
        // Transparent, so the sidebar can show the system's sidebar material.
        // Every window and overlay blends in sRGB, as AppKit and Core Animation do: the system's
        // translucent fills (white or black at 3–10 %) come out as light as they do in Apple's
        // own apps, not lighter as linear blending would make them.
        let mut app = App::new(spec)
            .srgb_blend(true)
            .window_options(WindowOptions::default().resizable(false).transparent(true))
            .titlebar(settings::titlebar())
            .fit_content_height().windowless().keep_running().on_focus(settings::on_focus).on_open_files(|_, paths, _| {
            // An image dropped on the app's icon or opened with "Open With".
            if let Some(path) = paths.first() {
                hub::open_image_at(path.to_path_buf());
            }
        });

        // One full-display picker per display.
        let mut pickers = Vec::new();
        let mut bounds = Vec::new();
        for (i, display) in displays.iter().enumerate() {
            let rect = display.native_bounds();
            let name: &'static str = Box::leak(format!("picker-{i}").into_boxed_str());
            let target = display.id.clone().map_or(DisplayTarget::Primary, DisplayTarget::Id);
            // Room for six native glass views: the capture toolbar's groups and the floating
            // readouts (size, hint) are glass over the content (HIG › Materials); past the cap Rune
            // falls back to a flat fill, so leave headroom over the default four.
            let picker = app.overlay(
                OverlaySpec::new(name, (rect[2] as f32, rect[3] as f32), picker::view)
                    .srgb_blend(true)
                    .max_native_materials(6)
                    .options(OverlayOptions {
                        display: target,
                        placement: Some(OverlayPlacement::FullScreen),
                        level: OverlayLevel::AboveStatus,
                        input: OverlayInput::All,
                        keys: KeyPolicy::OnDemand,
                        exclude_from_capture: true,
                        prewarm: true,
                        ..Default::default()
                    })
                    .on_key(picker::on_key)
                    .scenes(&[
                        ("idle", |p| p.pointer = Some([420.0, 260.0])),
                        ("selecting", |p| {
                            p.dragging = true;
                            p.sel = Some([180.0, 140.0, 520.0, 320.0]);
                            p.pointer = Some([700.0, 460.0]);
                        }),
                        ("snapped", |p| {
                            p.windows = vec![(1, [180.0, 140.0, 520.0, 320.0])];
                            p.dragging = true;
                            p.sel = Some([180.0, 140.0, 520.0, 320.0]);
                            p.anchor = Some([180.0, 140.0]);
                            p.pointer = Some([700.0, 460.0]);
                            p.anchor_snapped = snap::Snapped { x: true, y: true };
                            p.point_snapped = snap::Snapped { x: true, y: true };
                            p.lit = [true, true, true, true];
                        }),
                        ("adjusting", |p| {
                            p.sel = Some([180.0, 140.0, 520.0, 300.0]);
                            p.adjusting = true;
                            p.lit = [true, false, true, false];
                        }),
                        ("padded", |p| {
                            p.sel = Some([180.0, 140.0, 520.0, 300.0]);
                            p.adjusting = true;
                            p.padding = 16.0;
                        }),
                        ("scrolling", |p| {
                            p.mode = Mode::Scrolling;
                            p.sel = Some([180.0, 140.0, 520.0, 300.0]);
                            p.scroll = Some(picker::Scrolling { height: 1840.0, lost: false, auto: true });
                        }),
                        ("window", |p| {
                            p.mode = Mode::Window;
                            p.pointer = Some([500.0, 300.0]);
                            p.windows = vec![(1, [220.0, 150.0, 640.0, 420.0])];
                            p.over = Some(0);
                        }),
                    ]),
                Picker::new(rect),
            );
            pickers.push(picker);
            bounds.push(rect);
        }

        let quick = app.overlay(
            OverlaySpec::new("quick", quick::SIZE, quick::view).srgb_blend(true).scenes(&[("demo", |q| {
                if let Ok(shot) = editor::render_demo() {
                    quick::demo(q, shot);
                }
            })]).edge(ScreenEdge::Bottom).align(Align::Start).margin(0.0).inset(0.0).options(
                OverlayOptions { input: OverlayInput::Regions, level: OverlayLevel::Status, exclude_from_capture: true, ..Default::default() },
            ),
            Quick::default(),
        );
        let toast = app.overlay(
            OverlaySpec::new("toast", toast::SIZE, toast::view).srgb_blend(true).scenes(&[("copied", |t| t.text = "Copied to clipboard".into())]).edge(ScreenEdge::Top).margin(36.0).options(OverlayOptions {
                input: OverlayInput::None,
                level: OverlayLevel::AboveOverlays,
                exclude_from_capture: true,
                ..Default::default()
            }),
            Toast::default(),
        );

        let editor = App::new(AppSpec::<editor::Editor> {
            families: ("System Font", "ui-monospace"),
            min_size: Some(editor::MIN_SIZE),
            on_key: Some(editor::on_key),
            scenes: &[("demo", editor::demo), ("select", editor::demo_select), ("style", editor::demo_style), ("zoomed", |e| {
                editor::demo(e);
                e.zoom = Some(2.5);
                e.pan = [200.0, 120.0];
            }), ("crop", editor::demo_crop), ("backdrop", editor::demo_backdrop)],
            ..AppSpec::new("Glimp", editor::DEFAULT_SIZE, editor::init, editor::view)
        })
        .srgb_blend(true)
        .windowless()
        .keep_running()
        .titlebar(Titlebar::new(editor::TOOLBAR_H))
        .on_close(|editor, _| {
            editor.unload();
            hub::editor_closed();
        })
        // Every toolbar command is also in the menu bar (HIG › Toolbars), shown while the editor
        // is open. The standard Edit menu routes Undo, Redo and Copy to the editor's keys.
        .standard_menus();
        let mut editor = editor;
        for item in [
            MenuItem::new("Save", editor::save).menu("File").key_equivalent("cmd+s".parse().expect("a valid shortcut")),
            MenuItem::new("Save As…", editor::save_as).menu("File").key_equivalent("cmd+shift+s".parse().expect("a valid shortcut")),
            MenuItem::new("Copy Image", |s: &mut editor::Editor, _| editor::copy(s)).menu("File").key_equivalent("cmd+shift+c".parse().expect("a valid shortcut")),
            MenuItem::new("Zoom In", |s: &mut editor::Editor, _| s.zoom_in()).menu("View").key_equivalent("cmd+=".parse().expect("a valid shortcut")),
            MenuItem::new("Zoom Out", |s: &mut editor::Editor, _| s.zoom_out()).menu("View").key_equivalent("cmd+-".parse().expect("a valid shortcut")),
            MenuItem::new("Actual Size", |s: &mut editor::Editor, _| s.actual_size()).menu("View").key_equivalent("cmd+0".parse().expect("a valid shortcut")),
            MenuItem::new("Zoom to Fit", |s: &mut editor::Editor, _| s.zoom_to_fit()).menu("View").key_equivalent("cmd+9".parse().expect("a valid shortcut")),
        ] {
            editor = editor.menu_item(item);
        }

        hub::install(Hub { root: app.handle(), editor: editor.handle(), pickers, quick, toast, displays: bounds, prefs: Arc::new(Mutex::new(prefs.clone())), shortcuts: Mutex::new(Vec::new()) });
        if !headless {
            tray::install(&prefs);
            // Global shortcuts are registered once the app runs, so Settings can change them
            // later; one another app holds shows as unset in Settings.
            if let Some(hub) = hub::get() {
                hub.root.update(|s, _| {
                    for (mode, err) in hub::register_shortcuts() {
                        eprintln!("glimp: {} shortcut not registered: {err}", mode.title());
                        if let Some(at) = Mode::SHORTCUT_ORDER.iter().position(|m| *m == mode) {
                            s.recorders[at].mark_unregistered();
                        }
                    }
                });
            }
            // Off the app thread, once the menu bar item is up: everything the launch doesn't
            // need to wait for.
            let _ = rune::task::spawn("glimp.warm", || {
                if platform::permission::has_capture_permission() {
                    // Ask what can be captured, so the first capture finds the answer waiting
                    // (and ScreenCaptureKit loaded) rather than paying for both between the
                    // shortcut and the screenshot.
                    let _ = platform::screen::refresh_listing();
                    trace::mark("listing ready");
                } else if let Some(hub) = hub::get() {
                    // No access yet: ask now, which is what puts Glimp in Privacy & Security's
                    // list, then show Settings, where the banner explains what to do.
                    hub.root.update(|s, _| {
                        s.permission = false;
                        platform::permission::register_for_capture();
                    });
                    std::thread::sleep(std::time::Duration::from_millis(400));
                    hub::open_settings();
                }
                platform::screen::window_list();
                // Unsaved captures left in the cache by a run that ended with cards still up.
                // Only day-old ones, so another copy of Glimp that is running keeps its own.
                let day = std::time::Duration::from_secs(24 * 60 * 60);
                for entry in std::fs::read_dir(platform::paths::cache_dir()).into_iter().flatten().flatten() {
                    let age = entry.metadata().and_then(|m| m.modified()).ok().and_then(|at| at.elapsed().ok());
                    if age.is_some_and(|age| age > day) {
                        let _ = std::fs::remove_file(entry.path());
                    }
                }
            });
            // `glimp --settings` (debug builds): open Settings on launch, to look at it.
            if cfg!(debug_assertions) && std::env::args().any(|a| a == "--settings") {
                std::thread::spawn(|| {
                    std::thread::sleep(std::time::Duration::from_millis(400));
                    hub::open_settings();
                });
            }
            // `GLIMP_TRACE=1`: the launch's steps, from the process's start, once it has settled.
            // `GLIMP_AUTO=area,w1500,release,w1500,fullscreen` then runs those steps.
            if trace::on() {
                trace::mark("app set up");
                std::thread::spawn(|| {
                    std::thread::sleep(std::time::Duration::from_millis(1500));
                    let age = rune::process_age().unwrap_or_default();
                    let now = std::time::Instant::now();
                    for (name, at) in rune::marks::marks() {
                        let ms = age.as_secs_f64() * 1e3 - now.saturating_duration_since(at).as_secs_f64() * 1e3;
                        eprintln!("launch {ms:>9.2} ms  {name}");
                    }
                    for step in std::env::var("GLIMP_AUTO").unwrap_or_default().split(',') {
                        match step.trim() {
                            "area" => hub::start(Mode::Area),
                            "region" => hub::start(Mode::Region),
                            "window" => hub::start(Mode::Window),
                            "fullscreen" => hub::start(Mode::Fullscreen),
                            "scrolling" => hub::start(Mode::Scrolling),
                            "cancel" => hub::cancel_pick(),
                            // Let go of a drag, as the picker would.
                            "release" => hub::finish_pick([200.0, 150.0, 640.0, 420.0], Mode::Area),
                            "release-all" => hub::finish_pick(platform::screen::main_display_bounds(), Mode::Area),
                            "settings" => hub::open_settings(),
                            "quit" => hub::quit(),
                            "confirm" => hub::confirm_pick(),
                            "auto" => hub::set_autoscroll(true),
                            other => {
                                // `w250`: wait that many milliseconds.
                                if let Some(ms) = other.strip_prefix('w').and_then(|ms| ms.parse().ok()) {
                                    std::thread::sleep(std::time::Duration::from_millis(ms));
                                }
                                // `drag:200:300:800:600:400`: a drag on the first display's
                                // picker, through its own pointer handling, from one point to
                                // another (in the display's points) over that many milliseconds.
                                let n: Vec<f32> = other.strip_prefix("drag:").into_iter().flat_map(|d| d.split(':')).filter_map(|v| v.parse().ok()).collect();
                                if let (&[x0, y0, x1, y1, ms], Some(picker)) = (n.as_slice(), hub::get().and_then(|h| h.pickers.first())) {
                                    use rune::{PointerButton, PointerInput};
                                    picker.send_pointer(PointerInput::move_to(x0, y0));
                                    picker.send_pointer(PointerInput::down(x0, y0, PointerButton::Primary));
                                    for i in 1..=30 {
                                        let t = i as f32 / 30.0;
                                        std::thread::sleep(std::time::Duration::from_micros((ms * 1000.0 / 30.0) as u64));
                                        picker.send_pointer(PointerInput::move_to(x0 + (x1 - x0) * t, y0 + (y1 - y0) * t));
                                    }
                                    picker.send_pointer(PointerInput::up(x1, y1, PointerButton::Primary));
                                }
                            }
                        }
                    }
                });
            }
            // `glimp --open image.png`: straight into the editor.
            let args: Vec<String> = std::env::args().collect();
            if let Some(path) = args.iter().position(|a| a == "--open").and_then(|at| args.get(at + 1)) {
                let path = std::path::PathBuf::from(path);
                std::thread::spawn(move || {
                    // Give the event loop a moment to start before asking it for a window.
                    std::thread::sleep(std::time::Duration::from_millis(400));
                    hub::open_image_at(path);
                });
            }
        }
        vec![WindowSpec::from_app("settings", app).boxed(), WindowSpec::from_app("editor", editor).boxed()]
    });
}
