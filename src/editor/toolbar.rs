use rune::{
    Align, BackdropBlur, Color, El, Side, Spring, SpringPair, Transition, Tx, Vec2, col, el, icon, row, text,
    text_input,
};

use crate::ui;
use crate::ui::icons;
use crate::ui::theme::{Theme, metric, type_};

use super::annot::{Look, PALETTE, Tool, WIDTHS};
use super::render::{BACKDROPS, Backdrop, PADDINGS};
use super::stage::rgb;
use super::transform::{SCALES, Turn};
use super::{Editor, Pop, TOOLBAR_H, copy, fit_scale, render, save};

fn dimmed(control: El, disabled: bool) -> El {
    if disabled {
        control.disabled(true).opacity(0.3)
    } else {
        control
    }
}

fn tool_icon(tool: Tool) -> &'static rune::Icon {
    match tool {
        Tool::Select => &icons::SELECT,
        Tool::Crop => &icons::CROP,
        Tool::Arrow => &icons::ARROW,
        Tool::Line => &icons::LINE,
        Tool::Rect => &icons::RECT,
        Tool::Ellipse => &icons::ELLIPSE,
        Tool::Pen => &icons::PEN,
        Tool::Highlight => &icons::HIGHLIGHT,
        Tool::Text => &icons::TYPE,
        Tool::Counter => &icons::COUNTER,
        Tool::Pixelate => &icons::BLUR,
        Tool::Blur => &icons::DROPLET,
        Tool::Spotlight => &icons::SPOTLIGHT,
        Tool::Image => &icons::PHOTO,
    }
}

fn toggle(s: &mut Editor, pop: Pop) {
    s.commit_text();
    s.popover = if s.popover == Some(pop) { None } else { Some(pop) };
    if s.popover == Some(Pop::Image) {
        s.fill_size_fields();
    }
}

struct Style {
    color: Option<usize>,
    width: Option<usize>,
    can_fill: bool,
    filled: bool,
    text: Option<Look>,
}

fn style_of(s: &Editor) -> Style {
    let selected = s.selected.and_then(|i| s.doc.items.get(i));
    Style {
        color: selected
            .and_then(|a| PALETTE.iter().position(|(_, c)| *c == a.color))
            .or(selected.is_none().then_some(s.color)),
        width: selected
            .and_then(|a| WIDTHS.iter().position(|w| *w == a.width))
            .or(selected.is_none().then_some(s.width)),
        can_fill: selected.map_or(s.tool.can_fill(), |a| a.tool.can_fill()),
        filled: selected.map_or(s.fill, |a| a.filled),
        text: match (selected, &s.typing) {
            (_, Some(typing)) => Some(typing.look),
            (Some(a), _) => (a.tool == Tool::Text).then_some(a.look),
            (None, _) => (s.tool == Tool::Text).then_some(s.look),
        },
    }
}

pub(super) fn toolbar(s: &Editor, t: &Theme, leading: f32) -> El {
    let tool = |tool: Tool| {
        ui::bar_button(
            tool.label(),
            format!("{} ({})", tool.label(), tool.key().to_ascii_uppercase()),
            tool_icon(tool),
            s.tool == tool,
            t,
        )
        .on_press(move |s: &mut Editor| s.set_tool(tool))
    };
    let style = style_of(s);
    let ink = style.color.map_or(t.secondary, |i| rgb(PALETTE[i].1));
    let swatch = ui::bar_slot(
        "style-button",
        "Colour and Stroke".into(),
        s.popover == Some(Pop::Style),
        t,
    )
    .label("Style")
    .w_fit()
    .px(6.0)
    .gap(4.0)
    .on_press(|s: &mut Editor| toggle(s, Pop::Style))
    .child(el().size(18.0, 18.0).radius(9.0).fill(ink).border(
        if t.increase_contrast { 1.0 } else { 0.5 },
        if t.increase_contrast {
            t.contrast_border
        } else {
            t.tertiary
        },
    ))
    .child(icon(&icons::CHEVRON_UP_DOWN, 9.0).color(t.secondary));
    let background = ui::bar_button(
        "Background",
        "Background".into(),
        &icons::PHOTO,
        s.popover == Some(Pop::Background),
        t,
    )
    .key("background-button")
    .on_press(|s: &mut Editor| toggle(s, Pop::Background));
    let image = ui::bar_button(
        "Image",
        "Rotate, Flip and Resize".into(),
        &icons::ROTATE,
        s.popover == Some(Pop::Image),
        t,
    )
    .key("image-button")
    .on_press(|s: &mut Editor| toggle(s, Pop::Image));
    let mut tools = ui::bar_group("tools", "Tools", t)
        .role("toolbar")
        .children(Tool::ALL[..2].iter().map(|t| tool(*t)))
        .child(ui::bar_divider(t))
        .children(Tool::ALL[2..].iter().map(|t| tool(*t)));
    if s.tool != Tool::Crop {
        tools = tools
            .child(ui::bar_divider(t))
            .child(swatch)
            .child(background)
            .child(image);
    }

    let trailing = if s.tool == Tool::Crop {
        let text_button = |key: &'static str, label: &'static str| {
            ui::bar_slot(key, label.into(), false, t)
                .w_fit()
                .px(12.0)
                .child(text(label).font(type_::BODY).color(t.label))
        };
        row()
            .gap(metric::BAR_GAP)
            .items_center()
            .child(
                ui::bar_group("crop-actions", "Crop", t)
                    .child(text_button("crop-reset", "Reset").on_press(|s: &mut Editor| s.crop_draft = Some(s.full())))
                    .child(text_button("crop-cancel", "Cancel").on_press(|s: &mut Editor| s.set_tool(Tool::Select))),
            )
            .child(
                ui::bar_prominent("crop-apply", "Crop", t)
                    .help("Crop (Return)")
                    .on_press(|s: &mut Editor| s.apply_crop()),
            )
    } else {
        let mut edit = ui::bar_group("edit", "Edit", t);
        if s.selected.is_some() {
            edit = edit.child(
                ui::bar_button("Delete", "Delete (⌫)".into(), &icons::TRASH, false, t)
                    .on_press(|s: &mut Editor| s.delete_selected()),
            );
        }
        edit = edit
            .child(zoom_button(s, t))
            .child(ui::bar_divider(t))
            .child(
                dimmed(
                    ui::bar_button("Undo", "Undo (⌘Z)".into(), &icons::UNDO, false, t),
                    s.undo_stack.is_empty() && s.typing.is_none(),
                )
                .on_press(|s: &mut Editor| s.undo()),
            )
            .child(
                dimmed(
                    ui::bar_button("Redo", "Redo (⇧⌘Z)".into(), &icons::REDO, false, t),
                    s.redo_stack.is_empty(),
                )
                .on_press(|s: &mut Editor| s.redo()),
            )
            .child(
                ui::bar_button("Copy", "Copy to Clipboard (⌘C)".into(), &icons::COPY, false, t)
                    .on_press(|s: &mut Editor| copy(s)),
            );
        row().gap(metric::BAR_GAP).items_center().child(edit).child(
            ui::bar_prominent("save", "Save", t)
                .help("Save and Close (⌘S)")
                .on_press(|s: &mut Editor, tx: &mut Tx| save(s, tx)),
        )
    };

    row()
        .key("toolbar")
        .absolute(0.0, 0.0)
        .w_full()
        .h(TOOLBAR_H)
        .pl(leading)
        .pr(metric::BAR_GAP)
        .gap(metric::BAR_GAP)
        .items_center()
        .window_drag()
        .child(
            row().grow(1.0).min_w(0.0).child(
                text(s.title.as_str())
                    .key("title")
                    .font(type_::HEADLINE)
                    .color(t.label)
                    .truncate(),
            ),
        )
        .child(tools)
        .child(row().grow(1.0).justify_end().child(trailing))
}

pub(super) fn toolbar_pocket(t: &Theme) -> El {
    let solid = t.reduce_transparency || t.increase_contrast;
    el().key("toolbar-pocket")
        .absolute(0.0, 0.0)
        .w_full()
        .h(TOOLBAR_H)
        .backdrop_blur(BackdropBlur::new(20.0).saturate(1.4))
        .fill(if solid { t.under_page } else { t.under_page.alpha(0.78) })
        .border_sides(
            [0.0, 0.0, if t.increase_contrast { 1.0 } else { 0.5 }, 0.0],
            if t.increase_contrast {
                t.contrast_border
            } else {
                t.separator
            },
        )
        .inert()
        .transition(if t.reduce_motion {
            Transition::none()
        } else {
            Transition::opacity().springs(SpringPair::new(Spring::new(0.2, 0.0), Spring::new(0.2, 0.0)))
        })
}

pub(super) fn runs_under_toolbar(s: &Editor, window: (f32, f32)) -> bool {
    if s.shot.is_none() {
        return false;
    }
    let (cw, ch) = s.content_size();
    let k = s.zoom.unwrap_or_else(|| fit_scale((cw, ch), window));
    let pan = s.clamped_pan(s.pan, k);
    (window.1 - TOOLBAR_H) / 2.0 + pan[1] - ch * k / 2.0 < -0.5
}

fn zoom_button(s: &Editor, t: &Theme) -> El {
    let percent = format!("{}%", (s.scale() * 100.0).round() as i32);
    ui::bar_slot("zoom", "Zoom".into(), false, t)
        .w(68.0)
        .gap(3.0)
        .on_press(|s: &mut Editor, tx: &mut Tx| {
            let Some(at) = tx.press_point() else { return };
            let fitted = s.zoom.is_none();
            let menu = rune::PopupMenu::new()
                .item(rune::PopupItem::new("in", "Zoom In").key_equivalent("cmd+=".parse().expect("a valid shortcut")))
                .item(
                    rune::PopupItem::new("out", "Zoom Out").key_equivalent("cmd+-".parse().expect("a valid shortcut")),
                )
                .separator()
                .item(
                    rune::PopupItem::new("actual", "Actual Size")
                        .checked(s.zoom == Some(1.0))
                        .key_equivalent("cmd+0".parse().expect("a valid shortcut")),
                )
                .item(
                    rune::PopupItem::new("fit", "Zoom to Fit")
                        .checked(fitted)
                        .key_equivalent("cmd+9".parse().expect("a valid shortcut")),
                );
            tx.popup_menu(menu, at.window(), |s: &mut Editor, picked, _| match picked {
                Some("in") => s.zoom_in(),
                Some("out") => s.zoom_out(),
                Some("actual") => s.actual_size(),
                Some("fit") => s.zoom_to_fit(),
                _ => {}
            });
        })
        .child(text(percent).font(type_::BODY.features("'tnum' 1")).color(t.label))
        .child(icon(&icons::CHEVRON_UP_DOWN, 9.0).color(t.secondary))
}

fn chip(key: &'static str, selected: bool, t: &Theme, inner: El) -> El {
    el().key(key)
        .role("radio")
        .label(key)
        .help(key)
        .checked(selected)
        .focusable(true)
        .size(metric::HIT, metric::HIT)
        .center()
        .radius(metric::HIT / 2.0)
        .hover_fill(t.fill3)
        .press_fill(t.fill2)
        .child(
            el().size(22.0, 22.0)
                .center()
                .radius(11.0)
                .border(2.0, if selected { t.accent } else { Color::TRANSPARENT })
                .child(inner.size(16.0, 16.0).radius(8.0).border(
                    if t.increase_contrast { 1.0 } else { 0.5 },
                    if t.increase_contrast {
                        t.contrast_border
                    } else {
                        t.tertiary
                    },
                )),
        )
}

fn popover(key: &'static str, label: &'static str, anchor: &'static str, t: &Theme) -> El {
    let appear = if t.reduce_motion {
        Transition::opacity().springs(SpringPair::new(Spring::new(0.15, 0.0), Spring::new(0.12, 0.0)))
    } else {
        Transition::scale_anchor(0.94, Vec2::new(0.5, 0.0))
            .springs(SpringPair::new(Spring::new(0.35, 0.15), Spring::new(0.2, 0.0)))
    };
    ui::glass_popover(col().key(key).role("dialog").label(label).gap(8.0), t)
        .anchored(anchor, Side::Bottom, Align::Center, 6.0)
        .anchored_margin(metric::BAR_GAP)
        .transition(appear)
        .modal(true, |s: &mut Editor| s.popover = None)
        .on_escape(|s: &mut Editor, _: &mut Tx| s.popover = None)
}

fn popover_row(label: &'static str, t: &Theme, control: El) -> El {
    row()
        .min_h(metric::HIT)
        .items_center()
        .child(text(label).font(type_::BODY).color(t.secondary).w(64.0))
        .child(control)
}

pub(super) fn style_popover(s: &Editor, t: &Theme) -> El {
    let style = style_of(s);
    let swatches = PALETTE.iter().enumerate().map(|(i, (name, c))| {
        chip(name, style.color == Some(i), t, el().fill(rgb(*c))).on_press(move |s: &mut Editor| s.set_color(i))
    });
    let widths = WIDTHS.iter().enumerate().map(|(i, w)| {
        let dot = 3.0 + w * 1.2;
        let name: &'static str = ["Thin", "Medium", "Thick"][i];
        ui::bar_slot(name, name.to_string(), style.width == Some(i), t)
            .on_press(move |s: &mut Editor| s.set_width(i))
            .child(el().size(dot, dot).radius(dot / 2.0).fill(t.label))
    });
    let looks = Look::ALL.into_iter().map(|look| {
        ui::bar_slot(
            look.label(),
            format!("{} Text", look.label()),
            style.text == Some(look),
            t,
        )
        .w_fit()
        .px(10.0)
        .on_press(move |s: &mut Editor| s.set_look(look))
        .child(text(look.label()).font(type_::BODY).color(t.label))
    });
    let panel = popover("style-popover", "Style", "style-button", t)
        .child(popover_row(
            "Colour",
            t,
            row()
                .key("colors")
                .role("radiogroup")
                .label("Colour")
                .children(swatches),
        ))
        .child(popover_row(
            "Weight",
            t,
            row()
                .key("widths")
                .role("radiogroup")
                .label("Stroke Weight")
                .children(widths),
        ))
        .child(popover_row(
            "Fill",
            t,
            dimmed(
                ui::switch("Fill", "Fill Shape", style.filled && style.can_fill, t),
                !style.can_fill,
            )
            .on_press(|s: &mut Editor| s.toggle_fill()),
        ));
    let panel = match style.text {
        Some(_) => panel.child(popover_row(
            "Text",
            t,
            row()
                .key("looks")
                .role("radiogroup")
                .label("Text Style")
                .children(looks),
        )),
        None => panel,
    };
    if !matches!(s.tool, Tool::Pixelate | Tool::Blur) {
        return panel;
    }
    panel
        .child(el().w_full().h(0.5).fill(t.separator))
        .child(popover_row(
            "Text",
            t,
            ui::switch("Text Only", "Cover Only the Text in an Area", s.text_only, t)
                .on_press(|s: &mut Editor| s.text_only = !s.text_only),
        ))
        .child(popover_row(
            "",
            t,
            dimmed(
                ui::bar_slot("redact-sensitive", "Redact Sensitive Text (⇧⌘R)".into(), false, t)
                    .w_fit()
                    .px(10.0)
                    .child(
                        text(if s.scanning {
                            "Finding Text…"
                        } else {
                            "Redact Emails and Keys"
                        })
                        .font(type_::BODY)
                        .color(t.label),
                    ),
                s.scanning,
            )
            .on_press(|s: &mut Editor| s.find_text(s.redact_tool(), None)),
        ))
}

pub(super) fn backdrop_popover(s: &Editor, t: &Theme) -> El {
    let backdrop = s.doc.backdrop;
    let presets = BACKDROPS.iter().enumerate().map(|(i, (name, _, _))| {
        let stops: Vec<(f32, Color)> = render::backdrop_stops(i)
            .into_iter()
            .map(|(at, c)| (at, rgb(c)))
            .collect();
        chip(
            name,
            backdrop.is_some_and(|b| b.preset == i),
            t,
            el().linear_gradient(render::BACKDROP_ANGLE, stops),
        )
        .on_press(move |s: &mut Editor| {
            s.set_backdrop(|b| {
                Some(Backdrop {
                    preset: i,
                    ..b.unwrap_or_default()
                })
            })
        })
    });
    let none = chip(
        "None",
        backdrop.is_none(),
        t,
        el().fill(t.control_background)
            .center()
            .child(icon(&icons::CLOSE, 9.0).color(t.secondary)),
    )
    .on_press(|s: &mut Editor| s.set_backdrop(|_| None));
    let mut panel = popover("background-popover", "Background", "background-button", t).child(popover_row(
        "Style",
        t,
        row()
            .key("backdrops")
            .role("radiogroup")
            .label("Background")
            .child(none)
            .children(presets),
    ));
    if let Some(b) = backdrop {
        let paddings = PADDINGS.iter().enumerate().map(|(i, pad)| {
            let name: &'static str = ["Small Padding", "Medium Padding", "Large Padding"][i];
            let inset = 9.0 - i as f32 * 2.5;
            ui::bar_slot(name, name.to_string(), b.padding == *pad, t)
                .on_press(move |s: &mut Editor| {
                    s.set_backdrop(|b| {
                        b.map(|b| Backdrop {
                            padding: PADDINGS[i],
                            ..b
                        })
                    })
                })
                .child(
                    el().size(18.0, 14.0)
                        .radius(3.0)
                        .border(1.0, t.secondary)
                        .center()
                        .child(el().size(18.0 - inset, 14.0 - inset).radius(1.5).fill(t.label)),
                )
        });
        panel = panel
            .child(el().w_full().h(0.5).fill(t.separator))
            .child(popover_row(
                "Padding",
                t,
                row()
                    .key("paddings")
                    .role("radiogroup")
                    .label("Padding")
                    .children(paddings),
            ))
            .child(popover_row(
                "Shadow",
                t,
                ui::switch("Shadow", "Shadow", b.shadow, t)
                    .on_press(|s: &mut Editor| s.set_backdrop(|b| b.map(|b| Backdrop { shadow: !b.shadow, ..b }))),
            ));
    }
    panel
}

fn size_field(input: El, t: &Theme) -> El {
    el().w(64.0)
        .h(24.0)
        .px(6.0)
        .items_center()
        .radius(metric::CONTROL_RADIUS)
        .fill(t.control_background)
        .border(
            if t.increase_contrast { 1.0 } else { 0.5 },
            if t.increase_contrast {
                t.contrast_border
            } else {
                t.separator
            },
        )
        .child(input.w_full().color(t.label))
}

fn text_slot(key: &'static str, label: &'static str, help: String, t: &Theme) -> El {
    ui::bar_slot(key, help, false, t)
        .w_fit()
        .px(10.0)
        .child(text(label).font(type_::BODY).color(t.label))
}

pub(super) fn image_popover(s: &Editor, t: &Theme) -> El {
    let turn = |turn: Turn, glyph: &'static rune::Icon| {
        ui::bar_button(turn.label(), turn.label().into(), glyph, false, t).on_press(move |s: &mut Editor| s.turn(turn))
    };
    let scales = SCALES.iter().map(|(name, percent)| {
        let percent = *percent;
        text_slot(name, name, format!("Resize to {name}"), t).on_press(move |s: &mut Editor| {
            s.resize_percent(percent);
        })
    });
    let digits = type_::BODY.features("'tnum' 1");
    popover("image-popover", "Image", "image-button", t)
        .child(popover_row(
            "Rotate",
            t,
            row()
                .child(turn(Turn::Left, &icons::ROTATE_LEFT))
                .child(turn(Turn::Right, &icons::ROTATE)),
        ))
        .child(popover_row(
            "Flip",
            t,
            row()
                .child(turn(Turn::FlipH, &icons::FLIP_H))
                .child(turn(Turn::FlipV, &icons::FLIP_V)),
        ))
        .child(el().w_full().h(0.5).fill(t.separator))
        .child(popover_row(
            "Size",
            t,
            row()
                .gap(6.0)
                .items_center()
                .child(size_field(
                    text_input(&s.size_w, digits)
                        .key("size-width")
                        .label("Width in pixels")
                        .on_edit(|s: &mut Editor| &mut s.size_w)
                        .on_input_change(|s: &mut Editor, _: &mut Tx| s.width_typed())
                        .on_submit(|s: &mut Editor, _: &mut Tx| {
                            s.apply_typed_size();
                        }),
                    t,
                ))
                .child(text("×").font(type_::BODY).color(t.secondary))
                .child(size_field(
                    text_input(&s.size_h, digits)
                        .key("size-height")
                        .label("Height in pixels")
                        .on_edit(|s: &mut Editor| &mut s.size_h)
                        .on_input_change(|s: &mut Editor, _: &mut Tx| s.height_typed())
                        .on_submit(|s: &mut Editor, _: &mut Tx| {
                            s.apply_typed_size();
                        }),
                    t,
                ))
                .child(
                    text_slot("size-apply", "Resize", "Resize to These Pixels".into(), t).on_press(|s: &mut Editor| {
                        s.apply_typed_size();
                    }),
                ),
        ))
        .child(popover_row("Scale", t, row().children(scales)))
}
