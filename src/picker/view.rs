//! What the picker draws: the dimming around the selection, its handles and readouts, and
//! the bars for adjusting it and for a scrolling capture.

use rune::{Color, Cursor, Cx, El, PopupItem, PopupMenu, Shadow, Spring, SpringPair, TextStyle, Transition, Tx, el, icon, row, text};

use crate::capture::Mode;
use crate::prefs::{AREA_PADDINGS, padding_label};
use crate::ui::icons;
use crate::ui::theme::{Theme, metric, type_};
use crate::{hub, ui};

use super::geometry::window_under;
use super::{Gesture, Picker, Scrolling, on_drag};

/// Barely there: enough for the overlay to take the pointer, not enough to see.
const IDLE_VEIL: f32 = 0.01;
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
