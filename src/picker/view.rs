use rune::{
    Color, Cursor, Cx, El, PopupItem, PopupMenu, Shadow, Spring, SpringPair, TextStyle, Transition, Tx, el, icon, row,
    text,
};

use crate::capture::Mode;
use crate::prefs::{AREA_PADDINGS, padding_label};
use crate::ui::icons;
use crate::ui::theme::{Theme, metric, type_};
use crate::{hub, ui};

use super::geometry::window_under;
use super::ruler::Ruler;
use super::{Gesture, Lock, Picker, Scrolling, on_drag, precision};

const IDLE_VEIL: f32 = 0.01;
fn scrim(t: &Theme) -> Color {
    Color::BLACK.alpha(if t.increase_contrast { 0.45 } else { 0.4 })
}

fn dim(x: f32, y: f32, w: f32, h: f32, t: &Theme) -> El {
    el().absolute(x, y).size(w.max(0.0), h.max(0.0)).fill(scrim(t)).inert()
}

struct Ink {
    light: Color,
    dark: Color,
    dark_w: f32,
}

impl Ink {
    fn of(t: &Theme) -> Ink {
        if t.increase_contrast {
            Ink {
                light: Color::WHITE,
                dark: Color::BLACK.alpha(0.9),
                dark_w: 1.5,
            }
        } else {
            Ink {
                light: Color::WHITE.alpha(0.95),
                dark: Color::BLACK.alpha(0.45),
                dark_w: 1.0,
            }
        }
    }
}

fn surface(element: El, radius: f32, t: &Theme) -> El {
    if t.increase_contrast {
        element
            .radius(radius)
            .continuous_corners()
            .fill(t.window.alpha(1.0))
            .border(1.0, t.contrast_border)
    } else {
        ui::system_glass(element, radius, t)
    }
}

const READOUT: TextStyle = TextStyle::new(12.0, 590.0).lh(15.0).features("'tnum' 1");
const READOUT_LABEL: TextStyle = TextStyle::new(11.0, 500.0).lh(15.0);
const READOUT_GAP: f32 = 16.0;
const READOUT_H: f32 = 26.0;

fn readout(
    key: &'static str,
    parts: &[(&'static str, String)],
    at: [f32; 2],
    toward: [f32; 2],
    stage: (f32, f32),
    t: &Theme,
) -> El {
    let chars: f32 = parts
        .iter()
        .map(|(l, v)| (l.chars().count() + v.chars().count()) as f32 + 1.5)
        .sum();
    let w = (chars * 7.4 + 20.0).ceil();
    let after = |p: f32, size: f32, dir: f32, room: f32| {
        let (fwd, back) = (p + READOUT_GAP, p - READOUT_GAP - size);
        let fits_fwd = fwd + size <= room;
        let fits_back = back >= 0.0;
        if (dir >= 0.0 && fits_fwd) || !fits_back {
            fwd
        } else {
            back
        }
    };
    let x = after(at[0], w, toward[0], stage.0).clamp(4.0, (stage.0 - w - 4.0).max(4.0));
    let y = after(at[1], READOUT_H, toward[1], stage.1).clamp(4.0, (stage.1 - READOUT_H - 4.0).max(4.0));
    surface(
        row().key(key).absolute(x, y).w(w).h(READOUT_H).center().gap(10.0),
        READOUT_H / 2.0,
        t,
    )
    .inert()
    .children(parts.iter().map(|(label, value)| {
        row()
            .gap(4.0)
            .items_center()
            .children((!label.is_empty()).then(|| text(*label).font(READOUT_LABEL).color(t.secondary)))
            .child(text(value.as_str()).font(READOUT).color(t.label))
    }))
}

const HANDLE: f32 = 10.0;

fn handles([x, y, w, h]: [f32; 4], t: &Theme) -> Vec<El> {
    let ink = Ink::of(t);
    let spots = [
        (x, y),
        (x + w / 2.0, y),
        (x + w, y),
        (x + w, y + h / 2.0),
        (x + w, y + h),
        (x + w / 2.0, y + h),
        (x, y + h),
        (x, y + h / 2.0),
    ];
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

const BAR_OFFSET: f32 = 12.0;
const BAR_MARGIN: f32 = 8.0;

fn adjust_bar(s: &Picker, sel: [f32; 4], (sw, sh): (f32, f32), t: &Theme) -> El {
    let [x, y, w, h] = s.padded(sel);
    let bar_h = metric::BAR_H;
    let item_radius = metric::concentric(bar_h / 2.0, metric::BAR_INSET);
    let size = format!("{} × {}", w as i32, h as i32);
    let padding_text = padding_label(s.padding);

    let padding = ui::bar_slot("adjust-padding", "Padding around the selection".into(), false, t)
        .label("Padding")
        .w_fit()
        .px(10.0)
        .gap(5.0)
        .radius(item_radius)
        .on_press(|s: &mut Picker, tx: &mut Tx| {
            let Some(at) = tx.press_point() else { return };
            let current = s.padding;
            let menu = PopupMenu::new().items(
                AREA_PADDINGS
                    .iter()
                    .map(|p| PopupItem::new(format!("{p}"), padding_label(*p)).checked(*p == current)),
            );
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
    let lock_text = s.lock.label();
    let lock = ui::bar_slot(
        "adjust-lock",
        "Lock the aspect ratio or size".into(),
        s.lock != Lock::Free,
        t,
    )
    .label("Aspect ratio")
    .w_fit()
    .px(10.0)
    .gap(5.0)
    .radius(item_radius)
    .on_press(|s: &mut Picker, tx: &mut Tx| {
        let Some(at) = tx.press_point() else { return };
        let current = s.lock;
        let size = s.sel.map_or(Lock::Free, |[_, _, w, h]| Lock::Size(w, h));
        let choices = std::iter::once(Lock::Free)
            .chain(Lock::RATIOS)
            .chain((size != Lock::Free).then_some(size));
        let menu = PopupMenu::new().items(choices.map(|lock| {
            let label = match lock {
                Lock::Size(..) => format!("Fixed Size ({})", lock.label()),
                _ => lock.label(),
            };
            PopupItem::new(lock.id(), label).checked(lock == current)
        }));
        tx.popup_menu(menu, at.window(), |s: &mut Picker, picked, _| {
            if let Some(lock) = picked.map(Lock::parse) {
                s.set_lock(lock);
                hub::set_area_lock(lock);
            }
        });
    })
    .child(text(lock_text.clone()).font(type_::BODY).color(t.label))
    .child(icon(&icons::CHEVRON_UP_DOWN, 9.0).color(t.secondary));
    let piece = |key: &'static str| {
        surface(
            row().key(key).h(bar_h).px(metric::BAR_INSET).items_center(),
            bar_h / 2.0,
            t,
        )
        .hit()
        .cursor(Cursor::Default)
    };
    let selection = piece("adjust-selection")
        .child(
            text(size.clone())
                .key("adjust-size")
                .font(type_::BODY.features("'tnum' 1"))
                .color(t.secondary)
                .pl(10.0)
                .pr(4.0),
        )
        .child(padding)
        .child(lock);
    let cancel = piece("adjust-cancel-group").child(
        ui::bar_slot("adjust-cancel", "Cancel (Escape)".into(), false, t)
            .label("Cancel")
            .w_fit()
            .px(12.0)
            .radius(item_radius)
            .on_press(|_: &mut Picker| hub::cancel_pick())
            .child(text("Cancel").font(type_::BODY).color(t.label)),
    );
    let (verb, help) = if s.mode == Mode::Scrolling {
        ("Start", "Start Scrolling Capture (Return)")
    } else {
        ("Capture", "Capture (Return)")
    };
    let capture = surface(el().key("adjust-capture-glass").h(bar_h), bar_h / 2.0, t)
        .hit()
        .cursor(Cursor::Default)
        .child(
            ui::bar_prominent("adjust-capture", verb, t)
                .help(help)
                .on_press(|s: &mut Picker| s.confirm()),
        );

    let est = 2.0 * metric::BAR_INSET * 3.0
        + 2.0 * metric::BAR_GAP
        + 7.6 * (size.chars().count() + padding_text.chars().count() + lock_text.chars().count()) as f32
        + 34.0
        + 14.0
        + 9.0
        + 10.0
        + 20.0
        + 14.0
        + 70.0
        + 7.6 * 7.0
        + 36.0;
    place_bar("adjust-bar", "Selection", est, [x, y, w, h], (sw, sh), t)
        .child(selection)
        .child(cancel)
        .child(capture)
}

fn place_bar(
    key: &'static str,
    label: &'static str,
    est: f32,
    [x, y, w, h]: [f32; 4],
    (sw, sh): (f32, f32),
    t: &Theme,
) -> El {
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
    let bar = row()
        .key(key)
        .role("toolbar")
        .label(label)
        .gap(metric::BAR_GAP)
        .items_center()
        .h(bar_h);
    let bar = if est <= 2.0 * half {
        bar.absolute(mid - half, top).w(2.0 * half).justify_center()
    } else if mid < sw / 2.0 {
        bar.absolute(BAR_MARGIN, top)
            .w((sw - 2.0 * BAR_MARGIN).max(0.0))
            .justify_start()
    } else {
        bar.absolute(BAR_MARGIN, top)
            .w((sw - 2.0 * BAR_MARGIN).max(0.0))
            .justify_end()
    };
    let appear = if t.reduce_motion {
        Transition::opacity()
    } else {
        Transition::scale(0.96).springs(SpringPair::new(Spring::new(0.35, 0.12), Spring::new(0.2, 0.0)))
    };
    bar.transition(appear).enter_in_instant()
}

fn scroll_bar(scroll: Scrolling, area: [f32; 4], stage: (f32, f32), t: &Theme) -> El {
    let bar_h = metric::BAR_H;
    let item_radius = metric::concentric(bar_h / 2.0, metric::BAR_INSET);
    let grown = scroll.height > area[3] + 0.5;
    let size = format!("{} × {}", area[2] as i32, scroll.height.round() as i32);
    let status = match (scroll.auto, scroll.lost, grown) {
        (true, _, true) => format!("{size}  ·  Press Return to stop"),
        (true, _, false) => "Press Return to stop".to_string(),
        (false, true, _) => "Too fast: scroll back a little".to_string(),
        (false, false, false) => "Scroll to capture".to_string(),
        (false, false, true) => size,
    };
    let piece = |key: &'static str| {
        surface(
            row().key(key).h(bar_h).px(metric::BAR_INSET).items_center(),
            bar_h / 2.0,
            t,
        )
        .hit()
        .cursor(Cursor::Default)
    };
    let (auto_label, auto_help) = if scroll.auto {
        ("Stop Scrolling", "Stop Scrolling Here (Space)")
    } else {
        ("Auto-Scroll", "Scroll Automatically (Space)")
    };
    let est = 2.0 * metric::BAR_INSET * 3.0
        + 2.0 * metric::BAR_GAP
        + 7.6 * (status.chars().count() + auto_label.len()) as f32
        + 24.0
        + 24.0
        + 70.0
        + 7.6 * 4.0
        + 36.0;
    let auto = ui::bar_slot("scroll-auto", auto_help.into(), scroll.auto, t)
        .label(auto_label)
        .w_fit()
        .px(12.0)
        .radius(item_radius)
        .on_press(|s: &mut Picker| hub::set_autoscroll(!s.scroll.is_some_and(|scroll| scroll.auto)))
        .child(text(auto_label).font(type_::BODY).color(t.label));
    let progress = piece("scroll-status-group")
        .child(
            text(status)
                .key("scroll-status")
                .role("status")
                .font(type_::BODY.features("'tnum' 1"))
                .color(if scroll.lost || scroll.auto {
                    t.label
                } else {
                    t.secondary
                })
                .pl(10.0)
                .pr(8.0),
        )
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
        .child(
            ui::bar_prominent("scroll-done", "Done", t)
                .help("Finish Capture (Return)")
                .on_press(|s: &mut Picker| s.confirm()),
        );
    place_bar("scroll-bar", "Scrolling capture", est, area, stage, t)
        .child(progress)
        .child(cancel)
        .child(done)
}

fn scrolling_view(scroll: Scrolling, [x, y, w, h]: [f32; 4], (sw, sh): (f32, f32), t: &Theme) -> El {
    let ink = Ink::of(t);
    el().key("picker")
        .w_full()
        .h_full()
        .child(dim(0.0, 0.0, sw, y, t))
        .child(dim(0.0, y + h, sw, sh - y - h, t))
        .child(dim(0.0, y, x, h, t))
        .child(dim(x + w, y, sw - x - w, h, t))
        .child(
            el().key("selection")
                .absolute(x - 1.0, y - 1.0)
                .size(w + 2.0, h + 2.0)
                .border(1.0, ink.light)
                .outline(ink.dark_w, 0.0, ink.dark)
                .inert(),
        )
        .child(scroll_bar(scroll, [x, y, w, h], (sw, sh), t))
}

const DIAL: f32 = 132.0;
const DIAL_NUMBER: TextStyle = TextStyle::new(64.0, 600.0).lh(72.0).features("'tnum' 1");

fn countdown_view(left: u32, (sw, sh): (f32, f32), t: &Theme) -> El {
    let bar_h = metric::BAR_H;
    let item_radius = metric::concentric(bar_h / 2.0, metric::BAR_INSET);
    let (x, y) = ((sw - DIAL) / 2.0, (sh - DIAL) / 2.0);
    let dial = surface(
        el().key("countdown")
            .role("timer")
            .label(format!("Capturing in {left}"))
            .absolute(x, y)
            .size(DIAL, DIAL)
            .center(),
        DIAL / 2.0,
        t,
    )
    .inert()
    .child(text(format!("{left}")).font(DIAL_NUMBER).color(t.label));
    let cancel = surface(
        row()
            .key("countdown-cancel-group")
            .h(bar_h)
            .px(metric::BAR_INSET)
            .items_center(),
        bar_h / 2.0,
        t,
    )
    .hit()
    .cursor(Cursor::Default)
    .child(
        ui::bar_slot("countdown-cancel", "Cancel (Escape)".into(), false, t)
            .label("Cancel")
            .w_fit()
            .px(12.0)
            .radius(item_radius)
            .on_press(|_: &mut Picker| hub::cancel_pick())
            .child(text("Cancel").font(type_::BODY).color(t.label)),
    );
    el().key("picker").w_full().h_full().child(dial).child(
        row()
            .key("countdown-bar")
            .absolute(0.0, y + DIAL + BAR_OFFSET)
            .w(sw)
            .h(bar_h)
            .justify_center()
            .child(cancel),
    )
}

fn ruler_marks(r: Ruler, t: &Theme) -> Vec<El> {
    let ink = Ink::of(t);
    let [x, y, w, h] = r.span();
    let tick = |key: &'static str, [px, py]: [f32; 2]| {
        let (tw, th) = if r.horizontal() { (1.0, 11.0) } else { (11.0, 1.0) };
        el().key(key)
            .absolute(px - tw / 2.0, py - th / 2.0)
            .size(tw, th)
            .fill(t.accent)
            .outline(ink.dark_w, 0.0, ink.dark)
            .inert()
    };
    vec![
        el().key("ruler-line")
            .role("img")
            .label(format!("Measured {}", r.label()))
            .absolute(x - 0.5, y - 0.5)
            .size(w + 1.0, h + 1.0)
            .fill(t.accent)
            .outline(ink.dark_w, 0.0, ink.dark)
            .inert(),
        tick("ruler-a", r.a),
        tick("ruler-b", r.b),
    ]
}

fn ruler_bar(r: Ruler, stage: (f32, f32), t: &Theme) -> El {
    let bar_h = metric::BAR_H;
    let item_radius = metric::concentric(bar_h / 2.0, metric::BAR_INSET);
    let label = r.label();
    let piece = |key: &'static str| {
        surface(
            row().key(key).h(bar_h).px(metric::BAR_INSET).items_center(),
            bar_h / 2.0,
            t,
        )
        .hit()
        .cursor(Cursor::Default)
    };
    let slot = |key: &'static str, name: &'static str, help: &'static str| {
        ui::bar_slot(key, help.into(), false, t)
            .label(name)
            .w_fit()
            .px(12.0)
            .radius(item_radius)
            .child(text(name).font(type_::BODY).color(t.label))
    };
    let length = piece("ruler-length-group")
        .child(
            text(label.clone())
                .key("ruler-length")
                .role("status")
                .font(type_::BODY.features("'tnum' 1"))
                .color(t.label)
                .pl(10.0)
                .pr(8.0),
        )
        .child(
            slot("ruler-copy", "Copy", "Copy the Measurement").on_press(|s: &mut Picker| {
                if let Some(r) = s.ruler {
                    hub::copy_measurement(r.label());
                }
            }),
        );
    let cancel = piece("ruler-cancel-group")
        .child(slot("ruler-cancel", "Cancel", "Cancel (Escape)").on_press(|_: &mut Picker| hub::cancel_pick()));
    let stamp = surface(el().key("ruler-stamp-glass").h(bar_h), bar_h / 2.0, t)
        .hit()
        .cursor(Cursor::Default)
        .child(
            ui::bar_prominent("ruler-stamp", "Stamp", t)
                .help("Capture It with the Measurement Drawn On (Return)")
                .on_press(|s: &mut Picker| s.stamp_ruler()),
        );
    let est = 2.0 * metric::BAR_INSET * 3.0 + 2.0 * metric::BAR_GAP + 7.6 * (label.len() + 16) as f32 + 140.0;
    place_bar("ruler-bar", "Measurement", est, r.span(), stage, t)
        .child(length)
        .child(cancel)
        .child(stamp)
}

pub fn view(s: &Picker, cx: &mut Cx<Picker>) -> El {
    let (sw, sh) = cx.window_size();
    let t = Theme::of(cx);
    if let Some(left) = s.countdown {
        return countdown_view(left, (sw, sh), &t);
    }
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
            s.over = if s.mode == Mode::Window {
                window_under(&s.windows, p.window_x, p.window_y)
            } else {
                None
            };
        })
        .on_hover_change(|s: &mut Picker, on, _| {
            if !on && !s.dragging {
                s.pointer = None;
                s.hover = None;
                s.over = None;
            }
        })
        .on_secondary_press(|_: &mut Picker, _, _| hub::cancel_pick())
        .on_drag(on_drag)
        .children(
            s.still
                .as_ref()
                .filter(|still| still.frozen)
                .map(|still| precision::backdrop(still, (sw, sh))),
        );
    if let Some(r) = s.ruler {
        root = root.fill(Color::BLACK.alpha(IDLE_VEIL)).children(ruler_marks(r, &t));
        return if r.done && !s.dragging {
            root.child(ruler_bar(r, (sw, sh), &t))
        } else {
            let at = s.pointer.unwrap_or(r.b);
            root.child(readout(
                "ruler-readout",
                &[("", r.label())],
                at,
                [1.0, 1.0],
                (sw, sh),
                &t,
            ))
        };
    }

    match s.sel {
        Some([x, y, w, h]) => {
            let [px, py, pw, ph] = s.padded([x, y, w, h]);
            let dashes = |key: &'static str, color: Color, phase: f32| {
                el().key(key)
                    .absolute(px, py)
                    .size(pw, ph)
                    .border(1.0, color)
                    .border_dash(4.0, 4.0)
                    .border_dash_phase(phase)
                    .inert()
            };
            root = root
                .child(dim(0.0, 0.0, sw, py, &t))
                .child(dim(0.0, py + ph, sw, sh - py - ph, &t))
                .child(dim(0.0, py, px, ph, &t))
                .child(dim(px + pw, py, sw - px - pw, ph, &t))
                .children((s.padding > 0.0).then(|| dashes("padding", ink.light, 0.0)))
                .children((s.padding > 0.0).then(|| dashes("padding-dark", ink.dark, 4.0)))
                .child(
                    el().key("selection")
                        .absolute(x, y)
                        .size(w, h)
                        .border(1.0, ink.light)
                        .outline(ink.dark_w, 0.0, ink.dark)
                        .inert(),
                );
            let [left, right, top, bottom] = s.lit;
            let edge = |key: &'static str, ex: f32, ey: f32, ew: f32, eh: f32| {
                el().key(key).absolute(ex, ey).size(ew, eh).fill(t.accent).inert()
            };
            root = root
                .children(left.then(|| edge("snap-left", x - 1.0, y - 1.0, 2.0, h + 2.0)))
                .children(right.then(|| edge("snap-right", x + w - 1.0, y - 1.0, 2.0, h + 2.0)))
                .children(top.then(|| edge("snap-top", x - 1.0, y - 1.0, w + 2.0, 2.0)))
                .children(bottom.then(|| edge("snap-bottom", x - 1.0, y + h - 1.0, w + 2.0, 2.0)));
            if s.adjusting && s.gesture == Gesture::None {
                let fixed = matches!(s.lock, Lock::Size(..));
                root = root
                    .children((!fixed).then(|| handles([x, y, w, h], &t)).into_iter().flatten())
                    .child(adjust_bar(s, [x, y, w, h], (sw, sh), &t));
            } else {
                let at = s.pointer.unwrap_or([x + w, y + h]);
                let toward = [
                    if at[0] >= x + w / 2.0 { 1.0 } else { -1.0 },
                    if at[1] >= y + h / 2.0 { 1.0 } else { -1.0 },
                ];
                root = root.child(readout(
                    "size",
                    &[("", format!("{} × {}", pw as i32, ph as i32))],
                    at,
                    toward,
                    (sw, sh),
                    &t,
                ));
            }
        }
        None => {
            root = root.fill(Color::BLACK.alpha(IDLE_VEIL));
            if let Some((_, [x, y, w, h])) = s.over.and_then(|i| s.windows.get(i)) {
                let highlight = el()
                    .key("window-highlight")
                    .absolute(*x, *y)
                    .size(*w, *h)
                    .radius(metric::WINDOW_RADIUS)
                    .continuous_corners()
                    .fill(t.accent.alpha(0.24))
                    .border(2.0, t.accent)
                    .inert();
                root = root.child(if t.increase_contrast {
                    highlight.outline(ink.dark_w, 0.0, ink.dark)
                } else {
                    highlight
                });
            }
            if let Some([px, py]) = s.pointer.filter(|_| s.mode != Mode::Window && !s.adjusting) {
                root = root.child(readout(
                    "coordinates",
                    &[("X", format!("{}", px as i32)), ("Y", format!("{}", py as i32))],
                    [px, py],
                    [1.0, 1.0],
                    (sw, sh),
                    &t,
                ));
            }
        }
    }
    if let Some(at) = s.pointer.filter(|_| s.mode != Mode::Window) {
        if s.crosshair {
            root = root.children(precision::crosshair(at, (sw, sh), ink.light, ink.dark));
        }
        let steady = s.adjusting && s.gesture == Gesture::None || matches!(s.gesture, Gesture::Move { .. });
        if let (true, false, Some(still)) = (s.magnifier, steady, &s.still) {
            root = root.child(precision::magnifier(still, at, (sw, sh), ink.light, ink.dark, &t));
        }
    }
    root
}
