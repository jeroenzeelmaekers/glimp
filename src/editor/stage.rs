use rune::{
    Color, El, FillRule, ImageFilter, LineCap, Shadow, Shape, TextStyle, Tx, canvas, col, el, icon, text, text_input,
};

use crate::ui;
use crate::ui::icons;
use crate::ui::theme::{Theme, type_};

use super::annot::{Annotation, Tool};
use super::gestures::on_stage_drag;
use super::{Editor, Patch, TOOLBAR_H, annot, fit_scale, render, typeset};

pub(super) fn rgb(c: [u8; 3]) -> Color {
    Color::srgb_u8(c[0], c[1], c[2])
}

#[derive(Clone, Copy)]
struct Map {
    k: f32,
    origin: [f32; 2],
}

impl Map {
    fn pt(self, p: [f32; 2]) -> [f32; 2] {
        [(p[0] - self.origin[0]) * self.k, (p[1] - self.origin[1]) * self.k]
    }

    fn rect(self, [x, y, w, h]: [f32; 4]) -> [f32; 4] {
        let [sx, sy] = self.pt([x, y]);
        [sx, sy, w * self.k, h * self.k]
    }

    fn all(self, pts: &[[f32; 2]]) -> Vec<[f32; 2]> {
        pts.iter().map(|p| self.pt(*p)).collect()
    }
}

fn shape<'a>(items: impl Iterator<Item = &'a Annotation> + Clone, m: Map, stage: (f32, f32)) -> Shape {
    let mut shape = Shape::new();
    let mut holes = String::new();
    for a in items.clone().filter(|a| a.tool == Tool::Spotlight) {
        let [x, y, w, h] = m.rect(a.rect());
        holes.push_str(&format!("M{x} {y}h{w}v{h}h{}Z", -w));
    }
    if !holes.is_empty() {
        let d = format!("M0 0H{}V{}H0Z{holes}", stage.0, stage.1);
        shape = shape.fill_svg_with(&d, FillRule::EvenOdd, Color::BLACK.alpha(annot::SPOTLIGHT_DIM));
    }
    items.fold(shape, |shape, a| {
        let c = rgb(a.color);
        let w = (a.width * m.k).max(0.75);
        match a.tool {
            Tool::Arrow => {
                let (shaft, head) = annot::curved_arrow(a);
                match shaft.as_slice() {
                    [from, to] => shape.line(m.pt(*from), m.pt(*to), w, LineCap::Round, c),
                    points => shape.stroke(m.all(points), w, c),
                }
                .fill(m.all(&head), c)
            }
            Tool::Line if a.bend.is_some() => shape.stroke(m.all(&a.shaft()), w, c),
            Tool::Line => shape.line(m.pt(a.a), m.pt(a.b), w, LineCap::Round, c),
            Tool::Pen => match a.points.as_slice() {
                [p] => shape.line(m.pt(*p), m.pt(*p), w, LineCap::Round, c),
                points => shape.stroke(m.all(points), w, c),
            },
            Tool::Rect if a.filled => shape.rect(m.rect(a.rect()), c),
            Tool::Rect => shape.stroke(m.all(&annot::rect_outline(a.rect())), w, c),
            Tool::Ellipse if a.filled => shape.fill(m.all(&annot::ellipse(a.rect(), 72)), c),
            Tool::Ellipse => shape.stroke(m.all(&annot::ellipse(a.rect(), 72)), w, c),
            Tool::Highlight => shape.rect(m.rect(a.rect()), c.alpha(annot::HIGHLIGHT_ALPHA)),
            _ => shape,
        }
    })
}

fn text_radius(a: &Annotation) -> f32 {
    (a.font_size() * 0.3).round()
}

fn text_style(a: &Annotation, k: f32) -> TextStyle {
    let size = a.font_size();
    TextStyle::new(size * k, 700.0).lh(typeset::line_height(size) * k)
}

fn mark_el(a: &Annotation, i: usize, m: Map) -> Option<El> {
    let k = m.k;
    match a.tool {
        Tool::Text => {
            let [x, y] = m.pt(a.a);
            let (fill, ink) = a.look.colors(a.color);
            let label = text(a.text.as_str())
                .key(format!("text-{i}"))
                .font(text_style(a, k))
                .color(rgb(ink))
                .inert();
            Some(match fill {
                None => label.absolute(x, y),
                Some(fill) => {
                    let [px, py] = annot::text_pad(a.font_size());
                    el().key(format!("text-box-{i}"))
                        .absolute(x - px * k, y - py * k)
                        .px(px * k)
                        .py(py * k)
                        .radius(text_radius(a) * k)
                        .fill(rgb(fill))
                        .inert()
                        .child(label)
                }
            })
        }
        Tool::Counter => {
            let r = a.counter_radius() * k;
            let [x, y] = m.pt(a.a);
            let ink = if render::counter_ink(a.color) > 0.5 {
                Color::WHITE
            } else {
                Color::BLACK
            };
            Some(
                el().key(format!("counter-{i}"))
                    .absolute(x - r, y - r)
                    .size(r * 2.0, r * 2.0)
                    .radius(r)
                    .center()
                    .fill(rgb(a.color))
                    .inert()
                    .child(
                        text(a.number.to_string())
                            .font(TextStyle::new(a.counter_radius() * 1.05 * k, 700.0))
                            .color(ink),
                    ),
            )
        }
        _ => None,
    }
}

fn patch_el(p: &Patch, i: usize, m: Map) -> El {
    let [x, y, w, h] = m.rect(p.place);
    let patch = el()
        .key(format!("patch-{i}"))
        .absolute(x, y)
        .size(w, h)
        .pixels(&p.pixels)
        .inert();
    if p.tool == Tool::Pixelate {
        patch.image_filter(ImageFilter::Nearest)
    } else {
        patch
    }
}

fn handle(key: String, at: [f32; 2], t: &Theme, round: bool) -> El {
    el().key(key)
        .absolute(at[0] - 5.0, at[1] - 5.0)
        .size(10.0, 10.0)
        .radius(if round { 5.0 } else { 2.0 })
        .fill(Color::WHITE)
        .border(1.5, t.accent)
        .box_shadow(Shadow::core_animation(0.0, 1.0, 2.0, Color::BLACK.alpha(0.3)))
        .inert()
}

fn selection_chrome(a: &Annotation, m: Map, t: &Theme) -> Vec<El> {
    let [x, y, w, h] = m.rect(a.bounds());
    let pad = a.width * m.k / 2.0 + 4.0;
    let mut out = vec![
        el().key("selection")
            .absolute(x - pad, y - pad)
            .size(w + 2.0 * pad, h + 2.0 * pad)
            .radius(3.0)
            .border(1.0, t.accent)
            .border_dash(4.0, 3.0)
            .inert(),
    ];
    out.extend(
        a.handles()
            .into_iter()
            .enumerate()
            .map(|(i, p)| handle(format!("handle-{i}"), m.pt(p), t, true)),
    );
    out
}

fn crop_chrome(draft: [f32; 4], m: Map, stage: (f32, f32), scale: f32, t: &Theme) -> Vec<El> {
    let [x, y, w, h] = m.rect(draft);
    let scrim = Color::BLACK.alpha(if t.increase_contrast { 0.6 } else { 0.45 });
    let dim = |key: &'static str, x: f32, y: f32, w: f32, h: f32| {
        el().key(key)
            .absolute(x, y)
            .size(w.max(0.0), h.max(0.0))
            .fill(scrim)
            .inert()
    };
    let mut out = vec![
        dim("crop-top", 0.0, 0.0, stage.0, y),
        dim("crop-bottom", 0.0, y + h, stage.0, stage.1 - y - h),
        dim("crop-left", 0.0, y, x, h),
        dim("crop-right", x + w, y, stage.0 - x - w, h),
        el().key("crop-outline")
            .absolute(x - 1.0, y - 1.0)
            .size(w + 2.0, h + 2.0)
            .border(1.0, Color::BLACK.alpha(0.35))
            .inert(),
        el().key("crop")
            .absolute(x, y)
            .size(w, h)
            .border(1.0, Color::WHITE)
            .inert(),
    ];
    let corners = [[x, y], [x + w, y], [x + w, y + h], [x, y + h]];
    out.extend(
        corners
            .into_iter()
            .enumerate()
            .map(|(i, p)| handle(format!("crop-handle-{i}"), p, t, false)),
    );
    let edges = [
        [x, y + h / 2.0],
        [x + w, y + h / 2.0],
        [x + w / 2.0, y],
        [x + w / 2.0, y + h],
    ];
    out.extend(
        edges
            .into_iter()
            .enumerate()
            .map(|(i, p)| handle(format!("crop-edge-{i}"), p, t, false)),
    );
    let size = format!("{} × {}", (draft[2] * scale).round(), (draft[3] * scale).round());
    const READOUT: (f32, f32) = (104.0, 24.0);
    out.push(ui::glass(
        rune::row()
            .key("crop-size")
            .absolute(x + w / 2.0 - READOUT.0 / 2.0, (y + h - READOUT.1 - 8.0).max(y + 6.0))
            .size(READOUT.0, READOUT.1)
            .center()
            .inert()
            .child(text(size).font(type_::CALLOUT.features("'tnum' 1")).color(t.label)),
        READOUT.1 / 2.0,
        t,
    ));
    out
}

pub(super) fn stage(s: &Editor, t: &Theme, window: (f32, f32)) -> El {
    if s.shot.is_none() {
        return col()
            .key("stage")
            .w_full()
            .h_full()
            .pt(TOOLBAR_H)
            .center()
            .gap(6.0)
            .child(icon(&icons::PHOTO, 34.0).color(t.tertiary))
            .child(text("No capture to edit").font(type_::TITLE3).color(t.secondary));
    }
    let (iw, ih) = s.image_size();
    let [ox, oy, vw, vh] = s.view_rect();
    let cropping = s.tool == Tool::Crop;
    let backdrop = s.doc.backdrop.filter(|_| !cropping);
    let pad = backdrop.map_or(0.0, |b| b.padding);
    let k = s
        .zoom
        .unwrap_or_else(|| fit_scale((vw + 2.0 * pad, vh + 2.0 * pad), window));
    let dw = (vw * k).round().max(1.0);
    let k = dw / vw;
    let dh = vh * k;
    let m = Map { k, origin: [ox, oy] };
    let radius = backdrop.map_or(0.0, |b| b.radius * k);

    let items = s.doc.items.iter().chain(s.draft.iter());
    let patches = s.patches.iter().chain(std::iter::once(&s.draft_patch));
    let [ix, iy, _, _] = m.rect([0.0, 0.0, iw, ih]);
    let mut image = el()
        .key("canvas")
        .label("Capture")
        .size(dw, dh)
        .radius(radius)
        .clip_rounded(radius)
        .on_drag(on_stage_drag)
        .child({
            let image = el()
                .key("image")
                .absolute(ix, iy)
                .size(iw * k, ih * k)
                .pixels(&s.pixels)
                .inert();
            let px_per_pt = s.shot.as_ref().map_or(1.0, |shot| shot.scale);
            if k / px_per_pt >= 2.0 {
                image.image_filter(ImageFilter::Nearest)
            } else {
                image
            }
        })
        .children(
            patches
                .enumerate()
                .filter_map(|(i, p)| p.as_ref().map(|p| patch_el(p, i, m))),
        )
        .child(
            canvas(shape(items.clone(), m, (dw, dh)))
                .key("strokes")
                .absolute(0.0, 0.0)
                .size(dw, dh)
                .inert(),
        )
        .children(items.enumerate().filter_map(|(i, a)| mark_el(a, i, m)));
    if let Some(a) = s.selected.and_then(|i| s.doc.items.get(i)) {
        image = image.children(selection_chrome(a, m, t));
    }
    if let Some(draft) = s.crop_draft.filter(|_| cropping) {
        image = image.children(crop_chrome(
            draft,
            m,
            (dw, dh),
            s.shot.as_ref().map_or(1.0, |shot| shot.scale),
            t,
        ));
    }
    if let Some(typing) = &s.typing {
        let [x, y] = m.pt(typing.a);
        let (fill, ink) = typing.look.colors(typing.color);
        let [px, py] = fill.map_or([0.0, 0.0], |_| annot::text_pad(typing.font_size()));
        let mut field = text_input(&s.field, text_style(typing, k));
        if let Some(fill) = fill {
            field = field
                .fill(rgb(fill))
                .radius(text_radius(typing) * k)
                .px(px * k)
                .py(py * k);
        }
        image = image.child(
            field
                .key("typing")
                .label("Annotation text")
                .absolute(x - px * k, y - py * k)
                .min_w(24.0)
                .color(rgb(ink))
                .caret_color(rgb(ink))
                .on_edit(|s: &mut Editor| &mut s.field)
                .on_submit(|s: &mut Editor, _: &mut Tx| s.commit_text()),
        );
    }

    let (shadow_y, shadow_blur, shadow_alpha) = render::BACKDROP_SHADOW;
    let shadow = match backdrop {
        Some(b) if b.shadow => el().box_shadow(Shadow::core_animation(
            0.0,
            shadow_y * k,
            shadow_blur * k,
            Color::BLACK.alpha(shadow_alpha),
        )),
        Some(_) => el(),
        None => el()
            .box_shadow(Shadow::core_animation(
                0.0,
                1.0,
                3.0,
                Color::BLACK.alpha(if t.dark { 0.25 } else { 0.12 }),
            ))
            .box_shadow(Shadow::core_animation(
                0.0,
                10.0,
                30.0,
                Color::BLACK.alpha(if t.dark { 0.3 } else { 0.16 }),
            )),
    };
    let shadow = shadow
        .key("shadow")
        .absolute(pad * k, pad * k)
        .size(dw, dh)
        .radius(radius)
        .fill(Color::BLACK)
        .inert();
    let mut frame = el().key("frame").size(dw + 2.0 * pad * k, dh + 2.0 * pad * k);
    if let Some(b) = backdrop {
        let stops: Vec<(f32, Color)> = render::backdrop_stops(b.preset)
            .into_iter()
            .map(|(at, c)| (at, rgb(c)))
            .collect();
        frame = frame.linear_gradient(render::BACKDROP_ANGLE, stops);
    }
    let pan = s.clamped_pan(s.pan, k);
    el().key("stage")
        .w_full()
        .h_full()
        .center()
        .instant_changes()
        .clip_rounded(0.0)
        .on_layout(|s: &mut Editor, [_, _, w, h]| s.stage_size = (w, (h - TOOLBAR_H).max(0.0)))
        .on_magnify(|s: &mut Editor, e, tx| {
            tx.instant();
            let k = s.scale() * (1.0 + e.delta);
            s.zoom_to(k, Some([e.x, e.y - TOOLBAR_H]));
            true
        })
        .on_wheel(|s: &mut Editor, w, tx| {
            tx.instant();
            if w.mods.cmd {
                let k = s.scale() * (-w.dy * 0.01).exp();
                s.zoom_to(k, Some([w.x, w.y - TOOLBAR_H]));
                true
            } else {
                s.pan_by([w.dx, w.dy])
            }
        })
        .child(
            frame
                .child(shadow)
                .child(image.absolute(pad * k, pad * k))
                .offset(pan[0], pan[1] + TOOLBAR_H / 2.0),
        )
}
