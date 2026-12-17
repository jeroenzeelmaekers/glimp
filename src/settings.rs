use rune::{
    Color, Cx, El, Shadow, Shortcut, ShortcutError, Spring, SystemMaterial, TextEdit, Titlebar, Tx, col, el, icon, row,
    text, text_input,
};
use rune_headless::{ShortcutRecorder, ShortcutRecorderState, shortcut_error_message};

use crate::capture::Mode;
use crate::capture::shot::Format;
use crate::prefs::Prefs;
use crate::ui::theme::{Theme, metric, type_};
use crate::ui::{self, icons};
use crate::{hub, platform};

mod retention;
mod window;

pub const SIDEBAR_W: f32 = 200.0;
const ROW_H: f32 = 32.0;
const ROW_INSET: f32 = 10.0;
const ROW_RADIUS: f32 = 8.0;
const TILE: f32 = 20.0;
const PAGE_W: f32 = 520.0;
pub const WIDTH: f32 = SIDEBAR_W + PAGE_W + 2.0 * metric::WINDOW_MARGIN;
pub const HEADER_H: f32 = 52.0;
const MIN_H: f32 = 392.0;
pub const TRAFFIC_LIGHTS: (f32, f32) = (20.0, (HEADER_H - 14.0) / 2.0);
const SLIDE: Spring = Spring::new(0.3, 0.0);
pub const SIZE: (f32, f32) = (WIDTH, 420.0);

pub fn titlebar() -> Titlebar {
    Titlebar::new(HEADER_H).traffic_lights(TRAFFIC_LIGHTS.0, TRAFFIC_LIGHTS.1)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pane {
    General,
    Saving,
    Shortcuts,
}

impl Pane {
    pub const ALL: [Pane; 3] = [Pane::General, Pane::Saving, Pane::Shortcuts];

    pub fn title(self) -> &'static str {
        match self {
            Pane::General => "General",
            Pane::Saving => "Saving",
            Pane::Shortcuts => "Shortcuts",
        }
    }

    fn tint(self) -> Color {
        match self {
            Pane::General => Color::srgba_u8(142, 142, 147, 255),
            Pane::Saving => Color::srgba_u8(0, 122, 255, 255),
            Pane::Shortcuts => Color::srgba_u8(99, 99, 102, 255),
        }
    }

    fn glyph(self) -> &'static rune::Icon {
        match self {
            Pane::General => &icons::GEAR,
            Pane::Saving => &icons::SAVE,
            Pane::Shortcuts => &icons::KEYBOARD,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Pane::General => "general",
            Pane::Saving => "saving",
            Pane::Shortcuts => "shortcuts",
        }
    }

    pub fn from_id(id: &str) -> Pane {
        Pane::ALL.into_iter().find(|p| p.id() == id).unwrap_or(Pane::General)
    }
}

pub struct Root {
    pub prefs: Prefs,
    pub permission: bool,
    pub pane: Pane,
    pub recorders: [ShortcutRecorderState; Mode::SHORTCUT_ORDER.len()],
    pub prefix: TextEdit,
    pub focused: bool,
    pub clipboard: ShortcutRecorderState,
}

impl Root {
    pub fn new(prefs: Prefs, permission: bool) -> Root {
        let pane = Pane::from_id(&prefs.settings_pane);
        let recorders =
            Mode::SHORTCUT_ORDER.map(|m| ShortcutRecorderState::new(prefs.shortcut(m).parse::<Shortcut>().ok()));
        let prefix = TextEdit::new(prefs.file_prefix.as_str());
        let clipboard = ShortcutRecorderState::new(prefs.shortcut_clipboard.parse::<Shortcut>().ok());
        Root {
            clipboard,
            prefs,
            permission,
            pane,
            recorders,
            prefix,
            focused: true,
        }
    }
}

pub fn init() -> Root {
    Root::new(Prefs::load(), true)
}

pub(crate) fn change(s: &mut Root, f: impl FnOnce(&mut Prefs)) {
    f(&mut s.prefs);
    if let Some(hub) = hub::get() {
        *hub.prefs.lock().unwrap_or_else(|e| e.into_inner()) = s.prefs.clone();
    }
    #[cfg(not(test))]
    {
        let prefs = s.prefs.clone();
        std::thread::spawn(move || {
            if let Err(err) = prefs.save() {
                eprintln!("glimp: couldn't save preferences: {err}");
            }
        });
    }
}

pub fn show_pane(s: &mut Root, pane: Pane, tx: &mut Tx) {
    s.pane = pane;
    tx.set_title(pane.title());
    if s.prefs.settings_pane != pane.id() {
        change(s, |p| p.settings_pane = pane.id().into());
    }
}

pub fn on_focus(s: &mut Root, focused: bool, _: &mut Tx) {
    s.focused = focused;
    if focused {
        s.permission = platform::permission::has_capture_permission();
    }
}

fn tile(pane: Pane) -> El {
    let base = pane.tint();
    el().size(TILE, TILE)
        .center()
        .radius(5.0)
        .continuous_corners()
        .fill(base)
        .gradient(Color::WHITE.alpha(0.18), Color::TRANSPARENT)
        .child(icon(pane.glyph(), 13.0).color(Color::WHITE))
}

fn tab(pane: Pane, active: bool, focused: bool, t: &Theme) -> El {
    let (fill, ink) = match (active, focused) {
        (true, true) => (t.accent, t.on_accent),
        (true, false) => (t.fill, t.label),
        _ => (Color::TRANSPARENT, t.label),
    };
    row()
        .key(pane.id())
        .role("tab")
        .label(pane.title())
        .checked(active)
        .focusable(true)
        .w_full()
        .h(ROW_H)
        .px(8.0)
        .gap(8.0)
        .items_center()
        .radius(ROW_RADIUS)
        .continuous_corners()
        .fill(fill)
        .border(1.0, if active { t.contrast_border } else { Color::TRANSPARENT })
        .press_fill(if active { fill } else { t.fill3 })
        .press_on_down()
        .on_press(move |s: &mut Root, tx: &mut Tx| {
            tx.instant();
            show_pane(s, pane, tx);
        })
        .child(tile(pane))
        .child(text(pane.title()).font(type_::BODY).color(ink))
}

fn sidebar(s: &Root, t: &Theme) -> El {
    col()
        .key("sidebar")
        .role("tablist")
        .label("Settings")
        .w(SIDEBAR_W)
        .self_stretch()
        .px(ROW_INSET)
        .system_material(SystemMaterial::Sidebar)
        .fill(t.sidebar)
        .child(el().w_full().h(HEADER_H + 4.0).window_drag_only())
        .children(Pane::ALL.into_iter().map(|p| tab(p, p == s.pane, s.focused, t)))
}

fn header(s: &Root, t: &Theme) -> El {
    row()
        .key("titlebar")
        .w_full()
        .h(HEADER_H)
        .px(metric::WINDOW_MARGIN + 4.0)
        .items_center()
        .window_drag_only()
        .child(
            text(s.pane.title())
                .key("title")
                .font(type_::TITLE3_EMPHASIZED)
                .color(t.label),
        )
}

fn footnote(note: &'static str, t: &Theme) -> El {
    text(note)
        .w_full()
        .wrap()
        .font(type_::SUBHEADLINE)
        .color(t.secondary)
        .px(4.0)
}

fn permission_banner(t: &Theme) -> El {
    ui::group(t).child(
        row()
            .w_full()
            .padding(12.0)
            .gap(12.0)
            .items_start()
            .child(el().size(32.0, 32.0).center().radius(8.0).continuous_corners().fill(t.red.alpha(0.16)).child(icon(&icons::SCREEN, 18.0).color(t.red)))
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .gap(2.0)
                    .child(text("Screen Recording access is off").font(type_::BODY_EMPHASIZED).color(t.label))
                    .child(
                        text("Turn Glimp on in Privacy & Security › Screen & System Audio Recording, then quit and reopen Glimp. Not in the list? Click + below it and choose Glimp, or drag Glimp there from Finder.")
                            .w_full()
                            .wrap()
                            .font(type_::SUBHEADLINE)
                            .color(t.secondary),
                    )
                    .child(
                        row()
                            .gap(8.0)
                            .pt(6.0)
                            .child(ui::button("open-privacy", "Open Privacy Settings…", ui::ButtonKind::Prominent, t).on_press(|_: &mut Root| {
                                platform::permission::register_for_capture();
                                platform::permission::open_capture_settings();
                            }))
                            .children(platform::paths::bundle_path().map(|app| {
                                ui::button("reveal-app", "Show Glimp in Finder", ui::ButtonKind::Normal, t)
                                    .on_press(move |_: &mut Root| platform::paths::reveal_in_finder(&app))
                            })),
                    ),
            ),
    )
}

fn general(s: &Root, t: &Theme) -> El {
    let p = &s.prefs;
    let mut page = col().w_full().gap(20.0);
    if !s.permission {
        page = page.child(permission_banner(t));
    }
    page.child(
        ui::section("After Capture", t).child(
            ui::group(t)
                .child(ui::row("Show quick access thumbnail", t).child(
                    ui::switch("show-quick", "Show quick access thumbnail", p.show_quick_access, t).on_press(|s: &mut Root| change(s, |p| p.show_quick_access = !p.show_quick_access)),
                ))
                .child(ui::divider(t))
                .child(ui::row("Close thumbnail after", t).child(segmented(
                    "close-after",
                    "Close thumbnail after",
                    &crate::prefs::THUMBNAIL_CLOSE_AFTER.map(|v| (close_after_choice(v), v == p.thumbnail_close_after)),
                    t,
                    |s, i| change(s, |p| p.thumbnail_close_after = crate::prefs::THUMBNAIL_CLOSE_AFTER[i]),
                )))
                .child(ui::divider(t))
                .child(ui::row("Copy to clipboard", t).child(
                    ui::switch("copy", "Copy to clipboard", p.copy_after_capture, t).on_press(|s: &mut Root| change(s, |p| p.copy_after_capture = !p.copy_after_capture)),
                ))
                .child(ui::divider(t))
                .child(ui::row("Save automatically", t).child(
                    ui::switch("save", "Save automatically", p.save_after_capture, t).on_press(|s: &mut Root| change(s, |p| p.save_after_capture = !p.save_after_capture)),
                )),
        ),
    )
    .child(
        ui::section("Area and Region", t)
            .child(
                ui::group(t)
                    .child(ui::row("Snap regions to windows and edges", t).child(
                        ui::switch("snap", "Snap to windows and edges", p.snap_area, t).on_press(|s: &mut Root| change(s, |p| p.snap_area = !p.snap_area)),
                    ))

                    .child(ui::divider(t))
                    .child(ui::row("Padding", t).child(segmented(
                        "padding",
                        "Padding",
                        &crate::prefs::AREA_PADDINGS.map(|v| (padding_choice(v), v == p.area_padding)),
                        t,
                        |s, i| change(s, |p| p.area_padding = crate::prefs::AREA_PADDINGS[i]),
                    ))),
            )
            .child(footnote(
                "Capture Area takes what you drag the moment you let go. Capture Region waits so you can adjust it: its edges catch on window borders and lines inside apps (hold ⌘ to place them freely), and Return captures it. Padding adds room around either.",
                t,
            )),
    )
    .child(window::window_capture(p, t))
    .child(precision(p, t))
    .child(self_timer(p, t))
    .child(desktop(p, t))
}

fn precision(p: &Prefs, t: &Theme) -> El {
    ui::section("Precision", t)
        .child(
            ui::group(t)
                .child(ui::row("Show a magnifier at the pointer", t).child(
                    ui::switch("magnifier", "Show a magnifier at the pointer", p.magnifier, t)
                        .on_press(|s: &mut Root| change(s, |p| p.magnifier = !p.magnifier)),
                ))
                .child(ui::divider(t))
                .child(ui::row("Show a crosshair", t).child(
                    ui::switch("crosshair", "Show a crosshair", p.crosshair, t)
                        .on_press(|s: &mut Root| change(s, |p| p.crosshair = !p.crosshair)),
                ))
                .child(ui::divider(t))
                .child(ui::row("Freeze the screen while picking", t).child(
                    ui::switch("freeze", "Freeze the screen while picking", p.freeze_screen, t)
                        .on_press(|s: &mut Root| change(s, |p| p.freeze_screen = !p.freeze_screen)),
                )),
        )
        .child(footnote(
            "Freezing captures the screen the moment the picker opens, so menus, hover states and moving content hold still while you select; the area is cut from that frozen picture. Window and scrolling captures stay live.",
            t,
        ))
}

fn self_timer(p: &Prefs, t: &Theme) -> El {
    let delays = crate::prefs::TIMER_DELAYS.map(|v| (delay_choice(v), v == p.timer_delay));
    ui::section("Self-Timer", t)
        .child(ui::group(t).child(ui::row("Delay", t).child(segmented(
            "timer-delay",
            "Delay",
            &delays,
            t,
            |s, i| change(s, |p| p.timer_delay = crate::prefs::TIMER_DELAYS[i]),
        ))))
        .child(footnote(
            "Capture with Timer counts down, then captures the display under the pointer, so you can open a menu or hover over something first. Escape or Cancel stops it.",
            t,
        ))
}

fn desktop(p: &Prefs, t: &Theme) -> El {
    ui::section("Desktop", t)
        .child(ui::group(t).child(ui::row("Hide desktop icons in captures", t).child(
            ui::switch("hide-icons", "Hide desktop icons in captures", p.hide_desktop_icons, t)
                .on_press(|s: &mut Root| change(s, |p| p.hide_desktop_icons = !p.hide_desktop_icons)),
        )))
        .child(footnote(
            "Captures of an area, region or display leave out the icons and files on the desktop, showing the wallpaper behind them. The desktop itself stays as it is.",
            t,
        ))
}

fn delay_choice(seconds: u32) -> &'static str {
    match seconds {
        3 => "3 s",
        5 => "5 s",
        _ => "10 s",
    }
}

fn padding_choice(points: f32) -> &'static str {
    match points as i32 {
        0 => "None",
        4 => "4",
        8 => "8",
        16 => "16",
        24 => "24",
        _ => "32",
    }
}

fn close_after_choice(seconds: u32) -> &'static str {
    match seconds {
        0 => "Never",
        5 => "5 s",
        10 => "10 s",
        30 => "30 s",
        _ => "1 min",
    }
}

fn segmented(
    key: &'static str,
    label: &'static str,
    options: &[(&'static str, bool)],
    t: &Theme,
    pick: fn(&mut Root, usize),
) -> El {
    const INSET: f32 = 2.0;
    let inner_h = metric::CONTROL_H - 2.0 * INSET;
    let inner_r = metric::concentric(metric::CONTROL_H / 2.0, INSET);
    let mut track = row()
        .key(key)
        .role("radiogroup")
        .label(label)
        .h(metric::CONTROL_H)
        .padding(INSET)
        .equal_columns(options.len())
        .radius(metric::CONTROL_H / 2.0)
        .continuous_corners()
        .fill(t.fill3)
        .border(1.0, t.contrast_border);
    if let Some(chosen) = options.iter().position(|(_, on)| *on) {
        track = track.child(
            el().key("indicator")
                .a11y_hidden()
                .grid_cell(chosen)
                .h(inner_h)
                .radius(inner_r)
                .continuous_corners()
                .fill(if t.dark { Color::WHITE.alpha(0.26) } else { Color::WHITE })
                .border(if t.increase_contrast { 1.0 } else { 0.0 }, t.contrast_border)
                .box_shadow(Shadow::core_animation(
                    0.0,
                    0.5,
                    1.5,
                    Color::BLACK.alpha(if t.dark { 0.3 } else { 0.16 }),
                ))
                .motion(t.spring(SLIDE)),
        );
    }
    track.children(options.iter().enumerate().map(|(i, (name, on))| {
        row()
            .key(*name)
            .role("radio")
            .label(*name)
            .checked(*on)
            .focusable(true)
            .grid_cell(i)
            .h(inner_h)
            .px(10.0)
            .center()
            .radius(inner_r)
            .continuous_corners()
            .hover_fill(if *on { Color::TRANSPARENT } else { t.fill4 })
            .on_press(move |s: &mut Root| pick(s, i))
            .child(text(*name).font(type_::BODY).color(t.label))
    }))
}

fn saving(s: &Root, t: &Theme) -> El {
    let p = &s.prefs;
    let folder = p.save_dir.file_name().map_or_else(
        || p.save_dir.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    let formats: Vec<(&'static str, bool)> = Format::ALL.iter().map(|f| (f.label(), *f == p.format)).collect();
    let example = format!(
        "{}.{}",
        crate::capture::file::stem(&p.file_prefix, "2026-12-14 at 15.42.10", "Safari", 1),
        p.format.extension()
    );
    col().w_full().gap(20.0).child(
        ui::section("Files", t).child(
            ui::group(t)
                .child(
                    ui::row("Save screenshots to", t)
                        .child(
                            text(folder)
                                .font(type_::BODY)
                                .color(t.secondary)
                                .truncate_middle()
                                .max_w(180.0),
                        )
                        .child(
                            ui::button("choose-folder", "Choose…", ui::ButtonKind::Normal, t).on_press(
                                |_: &mut Root, tx: &mut Tx| {
                                    tx.open_folder(rune::FileDialogOptions::default(), |s: &mut Root, result, _| {
                                        if let Ok(Some(path)) = result {
                                            change(s, |p| p.save_dir = path);
                                        }
                                    });
                                },
                            ),
                        ),
                )
                .child(ui::divider(t))
                .child(
                    ui::row("Format", t).child(segmented("format", "Format", &formats, t, |s, i| {
                        change(s, |p| p.format = Format::ALL[i])
                    })),
                )
                .child(ui::divider(t))
                .child(
                    ui::row("File name", t).child(
                        el().key("prefix-field")
                            .w(180.0)
                            .h(metric::CONTROL_H)
                            .px(8.0)
                            .center_y()
                            .radius(metric::CONTROL_RADIUS)
                            .continuous_corners()
                            .fill(t.control_background)
                            .border(
                                if t.increase_contrast { 1.0 } else { 0.5 },
                                if t.increase_contrast {
                                    t.contrast_border
                                } else {
                                    t.separator
                                },
                            )
                            .child(
                                text_input(&s.prefix, type_::BODY)
                                    .key("prefix")
                                    .label("File name")
                                    .w_full()
                                    .placeholder("None", t.tertiary)
                                    .color(t.label)
                                    .on_edit(|s: &mut Root| &mut s.prefix)
                                    .on_input_change(|s: &mut Root, _: &mut Tx| {
                                        let prefix = s.prefix.text.trim().to_string();
                                        change(s, |p| p.file_prefix = prefix);
                                    }),
                            ),
                    ),
                )
                .child(ui::divider(t))
                .child(
                    ui::row("Example", t).child(
                        text(example)
                            .key("example")
                            .font(type_::BODY)
                            .color(t.secondary)
                            .truncate_middle()
                            .max_w(300.0),
                    ),
                ),
        )
        .child(footnote(
            "Plain text is a prefix before the date and time. Or build the name from {date}, {time}, {app} (the app in front) and {counter} (the first number not yet in the folder).",
            t,
        )),
    )
    .child(retention::capture_history(p, t))
}

fn recorder_lens(i: usize) -> impl for<'a> Fn(&'a mut Root) -> &'a mut ShortcutRecorderState + 'static {
    move |s: &mut Root| &mut s.recorders[i]
}

fn record(s: &mut Root, mode: Mode, next: Option<&Shortcut>) -> Result<(), ShortcutError> {
    hub::set_shortcut(mode, next)?;
    let value = next.map(ToString::to_string).unwrap_or_default();
    change(s, |p| *p.shortcut_mut(mode) = value);
    hub::shortcuts_changed(&s.prefs);
    Ok(())
}

fn record_clipboard(s: &mut Root, next: Option<&Shortcut>) -> Result<(), ShortcutError> {
    hub::set_clipboard_shortcut(next)?;
    let value = next.map(ToString::to_string).unwrap_or_default();
    change(s, |p| p.shortcut_clipboard = value);
    hub::shortcuts_changed(&s.prefs);
    Ok(())
}

fn clipboard_field(s: &Root, t: &Theme) -> El {
    let state = &s.clipboard;
    let recorder = ShortcutRecorder::new("shortcut-clipboard", state, recorder_look(state, t), |s: &mut Root| {
        &mut s.clipboard
    })
    .label("Open clipboard image")
    .on_change(|s: &mut Root, next, _| record_clipboard(s, next))
    .build();
    let mut wrap = el().key("shortcut-wrap-clipboard").child(recorder);
    if state.shortcut().is_some() && !state.is_recording() {
        wrap = wrap.child(
            clear_badge("clear-clipboard", t)
                .on_press(|s: &mut Root| {
                    if record_clipboard(s, None).is_ok() {
                        s.clipboard = ShortcutRecorderState::new(None);
                    }
                })
                .absolute(
                    132.0 - 2.0 - metric::HIT_MIN,
                    (metric::CONTROL_H - metric::HIT_MIN) / 2.0,
                ),
        );
    }
    wrap
}

fn recorder_look(state: &ShortcutRecorderState, t: &Theme) -> El {
    let recording = state.is_recording();
    let keys: String = state.keycaps().concat();
    let (label, ink) = match (keys.is_empty(), recording) {
        (true, true) => ("Type Shortcut".to_string(), t.secondary),
        (true, false) => ("Record Shortcut".to_string(), t.tertiary),
        (false, _) => (keys, t.label),
    };
    row()
        .w(132.0)
        .h(metric::CONTROL_H)
        .pl(10.0)
        .pr(4.0)
        .items_center()
        .radius(metric::CONTROL_RADIUS)
        .continuous_corners()
        .fill(t.fill3)
        .border(
            if recording {
                2.0
            } else if t.increase_contrast {
                1.0
            } else {
                0.0
            },
            if recording { t.accent } else { t.contrast_border },
        )
        .child(
            text(label)
                .font(type_::BODY.features("'tnum' 1"))
                .color(ink)
                .grow(1.0)
                .truncate(),
        )
}

fn clear_badge(key: &'static str, t: &Theme) -> El {
    el().key(key)
        .role("button")
        .label("Clear Shortcut")
        .help("Clear Shortcut")
        .size(metric::HIT_MIN, metric::HIT_MIN)
        .center()
        .child(
            el().size(14.0, 14.0)
                .center()
                .radius(7.0)
                .fill(t.tertiary)
                .hover_fill(t.secondary)
                .child(icon(&icons::CLOSE, 8.0).color(t.window)),
        )
}

fn shortcut_field(s: &Root, i: usize, t: &Theme) -> El {
    let mode = Mode::SHORTCUT_ORDER[i];
    let state = &s.recorders[i];
    let recording = state.is_recording();
    let keys: String = state.keycaps().concat();
    let (label, ink) = match (keys.is_empty(), recording) {
        (true, true) => ("Type Shortcut".to_string(), t.secondary),
        (true, false) => ("Record Shortcut".to_string(), t.tertiary),
        (false, _) => (keys, t.label),
    };
    let field = row()
        .w(132.0)
        .h(metric::CONTROL_H)
        .pl(10.0)
        .pr(4.0)
        .items_center()
        .radius(metric::CONTROL_RADIUS)
        .continuous_corners()
        .fill(t.fill3)
        .border(
            if recording {
                2.0
            } else if t.increase_contrast {
                1.0
            } else {
                0.0
            },
            if recording { t.accent } else { t.contrast_border },
        )
        .child(
            text(label)
                .font(type_::BODY.features("'tnum' 1"))
                .color(ink)
                .grow(1.0)
                .truncate(),
        );
    let recorder = ShortcutRecorder::new(format!("shortcut-{i}"), state, field, recorder_lens(i))
        .label(mode.title())
        .on_change(move |s: &mut Root, next, _| record(s, mode, next))
        .build();
    let clear = (state.shortcut().is_some() && !recording).then(|| {
        el().key(format!("clear-{i}"))
            .role("button")
            .label("Clear Shortcut")
            .help("Clear Shortcut")
            .size(metric::HIT_MIN, metric::HIT_MIN)
            .center()
            .on_press(move |s: &mut Root| {
                if record(s, mode, None).is_ok() {
                    s.recorders[i] = ShortcutRecorderState::new(None);
                }
            })
            .child(
                el().size(14.0, 14.0)
                    .center()
                    .radius(7.0)
                    .fill(t.tertiary)
                    .hover_fill(t.secondary)
                    .child(icon(&icons::CLOSE, 8.0).color(t.window)),
            )
    });
    let mut wrap = el().key(format!("shortcut-wrap-{i}")).child(recorder);
    if let Some(clear) = clear {
        wrap = wrap.child(clear.absolute(
            132.0 - 2.0 - metric::HIT_MIN,
            (metric::CONTROL_H - metric::HIT_MIN) / 2.0,
        ));
    }
    wrap
}

fn shortcuts(s: &Root, t: &Theme) -> El {
    let mut group = ui::group(t);
    for (i, mode) in Mode::SHORTCUT_ORDER.into_iter().enumerate() {
        if i > 0 {
            group = group.child(ui::divider(t));
        }
        group = group.child(ui::row(mode.title(), t).child(shortcut_field(s, i, t)));
        if let Some(err) = s.recorders[i].error() {
            group = group.child(
                text(shortcut_error_message(err, s.recorders[i].refused()))
                    .key(format!("shortcut-error-{i}"))
                    .role("alert")
                    .font(type_::SUBHEADLINE)
                    .color(t.red)
                    .px(12.0)
                    .pb(10.0),
            );
        }
    }
    col()
        .w_full()
        .gap(8.0)
        .child(ui::section("Capture", t).child(group))
        .child(
            ui::section("Editor", t).child({
                let mut editor = ui::group(t).child(ui::row("Open clipboard image", t).child(clipboard_field(s, t)));
                if let Some(err) = s.clipboard.error() {
                    editor = editor.child(
                        text(shortcut_error_message(err, s.clipboard.refused()))
                            .key("shortcut-error-clipboard")
                            .role("alert")
                            .font(type_::SUBHEADLINE)
                            .color(t.red)
                            .px(12.0)
                            .pb(10.0),
                    );
                }
                editor
            }),
        )
        .child(footnote("Click a shortcut, then press the keys. Delete clears it; Escape cancels. macOS keeps ⌘⇧3, ⌘⇧4 and ⌘⇧5 for its own screenshots.", t))
}

pub fn view(s: &Root, cx: &mut Cx<Root>) -> El {
    let t = Theme::of(cx);
    let pane = match s.pane {
        Pane::General => general(s, &t),
        Pane::Saving => saving(s, &t),
        Pane::Shortcuts => shortcuts(s, &t),
    };
    row().key("settings").w_full().min_h(MIN_H).child(sidebar(s, &t)).child(
        col()
            .key("content")
            .grow(1.0)
            .self_stretch()
            .fill(t.window)
            .child(header(s, &t))
            .child(
                col()
                    .key("page")
                    .w_full()
                    .px(metric::WINDOW_MARGIN)
                    .pb(metric::WINDOW_MARGIN)
                    .child(pane.key(s.pane.id().to_owned() + "-pane")),
            ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runtime() -> rune::Runtime<Root> {
        let root = Root::new(Prefs::default(), true);
        let mut rt = rune::Runtime::new(
            root,
            view,
            SIZE,
            rune::Env {
                system_dark: false,
                scale: 2.0,
            },
        );
        rt.frame(0.0);
        rt
    }

    #[test]
    fn the_pane_buttons_switch_panes() {
        let mut rt = runtime();
        assert!(rt.find("general-pane").is_some() && rt.find("choose-folder").is_none());
        let (x, y) = rt.find("saving").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        assert_eq!(rt.state.pane, Pane::Saving);
        assert!(rt.find("choose-folder").is_some() && rt.find("show-quick").is_none());
        assert_eq!(rt.state.prefs.settings_pane, "saving", "remembered for next time");
    }

    #[test]
    fn nothing_is_drawn_under_the_traffic_lights() {
        let rt = runtime();
        let (lx, ly) = TRAFFIC_LIGHTS;
        let lights = [lx, ly, 54.0, 14.0];
        let (tx, ty) = rt.find("title").unwrap();
        let (gx, gy) = rt.find("general").unwrap();
        for (key, x, y) in [("title", tx, ty), ("first pane button", gx, gy)] {
            let inside = x >= lights[0] && x <= lights[0] + lights[2] && y >= lights[1] && y <= lights[1] + lights[3];
            assert!(!inside, "the {key} is clear of the traffic lights");
        }
        assert!(gy > ly + 14.0, "the panes start below the traffic lights");
        assert!(tx > SIDEBAR_W, "the title is on the content side");
        let (_, page_y) = rt.find("page").unwrap();
        assert!(page_y >= HEADER_H, "the page starts below the title bar");
    }

    fn click(rt: &mut rune::Runtime<Root>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is on screen"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
    }

    #[test]
    fn the_format_and_prefix_change_the_file_name() {
        let mut rt = runtime();
        click(&mut rt, "saving");
        click(&mut rt, "HEIC");
        assert_eq!(rt.state.prefs.format, Format::Heic);
        click(&mut rt, "prefix");
        for _ in 0.."Glimp".len() {
            rt.key(rune::KeyEvent::from(rune::Key::Backspace));
        }
        rt.frame(0.0);
        assert_eq!(rt.state.prefs.file_prefix, "", "the prefix can be removed");
        assert_eq!(
            crate::capture::file::file_name(&rt.state.prefs.file_prefix, "x", rt.state.prefs.format),
            "x.heic"
        );
    }

    #[test]
    fn a_shortcut_is_recorded_from_the_keys_pressed() {
        let mut rt = runtime();
        click(&mut rt, "shortcuts");
        click(&mut rt, "shortcut-0");
        assert!(rt.state.recorders[0].is_recording());
        assert!(rt.find("shortcut-0").is_some());
        rt.state.recorders[0].finish_change(Some("alt+shift+a".parse().unwrap()), Ok(()));
        assert_eq!(
            rt.state.recorders[0].shortcut().map(ToString::to_string).as_deref(),
            Some("alt+shift+a")
        );
        click(&mut rt, "shortcuts");
        assert!(rt.find("clear-0").is_some(), "a set shortcut can be cleared");
        click(&mut rt, "clear-0");
        assert_eq!(rt.state.recorders[0].shortcut(), None);
        assert_eq!(rt.state.prefs.shortcut_area, "", "clearing it clears the preference");
    }

    #[test]
    fn a_thumbnail_can_be_set_to_close_on_its_own() {
        let mut rt = runtime();
        assert!(rt.find("close-after").is_some());
        click(&mut rt, "30 s");
        assert_eq!(rt.state.prefs.thumbnail_close_after, 30);
        click(&mut rt, "Never");
        assert_eq!(rt.state.prefs.thumbnail_close_after, 0);
    }

    #[test]
    fn the_precision_aids_are_switched_in_general() {
        let env = rune::Env {
            system_dark: false,
            scale: 2.0,
        };
        let mut rt = rune::Runtime::new(Root::new(Prefs::default(), true), view, (WIDTH, 1000.0), env);
        rt.frame(0.0);
        for key in ["magnifier", "crosshair", "freeze"] {
            click(&mut rt, key);
        }
        let p = &rt.state.prefs;
        assert!(p.magnifier && p.crosshair && p.freeze_screen);
    }

    #[test]
    fn the_self_timer_delay_is_chosen_in_general() {
        let env = rune::Env {
            system_dark: false,
            scale: 2.0,
        };
        let mut rt = rune::Runtime::new(Root::new(Prefs::default(), true), view, (WIDTH, 1200.0), env);
        rt.frame(0.0);
        assert_eq!(rt.state.prefs.timer_delay, 5);
        click(&mut rt, "timer-delay/10 s");
        assert_eq!(rt.state.prefs.timer_delay, 10);
        assert_eq!(
            rt.state.recorders.len(),
            Mode::SHORTCUT_ORDER.len(),
            "and it has a shortcut"
        );
    }

    #[test]
    fn desktop_icons_are_hidden_from_general() {
        let env = rune::Env {
            system_dark: false,
            scale: 2.0,
        };
        let mut rt = rune::Runtime::new(Root::new(Prefs::default(), true), view, (WIDTH, 1400.0), env);
        rt.frame(0.0);
        assert!(!rt.state.prefs.hide_desktop_icons);
        click(&mut rt, "hide-icons");
        assert!(rt.state.prefs.hide_desktop_icons);
    }

    #[test]
    fn the_clipboard_shortcut_is_recorded_and_cleared() {
        let env = rune::Env {
            system_dark: false,
            scale: 2.0,
        };
        let mut rt = rune::Runtime::new(Root::new(Prefs::default(), true), view, (WIDTH, 900.0), env);
        rt.frame(0.0);
        click(&mut rt, "shortcuts");
        click(&mut rt, "shortcut-clipboard");
        assert!(rt.state.clipboard.is_recording());
        rt.state
            .clipboard
            .finish_change(Some("alt+shift+v".parse().unwrap()), Ok(()));
        click(&mut rt, "shortcuts");
        assert!(rt.find("clear-clipboard").is_some());
        click(&mut rt, "clear-clipboard");
        assert_eq!(rt.state.clipboard.shortcut(), None);
        assert_eq!(rt.state.prefs.shortcut_clipboard, "");
    }

    #[test]
    fn the_history_retention_is_chosen_in_saving() {
        let mut rt = runtime();
        click(&mut rt, "saving");
        assert_eq!(rt.state.prefs.history_days, 7);
        click(&mut rt, "keep-history/Off");
        assert_eq!(rt.state.prefs.history_days, 0);
        click(&mut rt, "keep-history/1 month");
        assert_eq!(rt.state.prefs.history_days, 30);
    }

    #[test]
    fn panes_round_trip_through_their_ids() {
        for pane in Pane::ALL {
            assert_eq!(Pane::from_id(pane.id()), pane);
        }
        assert_eq!(Pane::from_id("gone"), Pane::General);
    }
}
