pub mod icons;
pub mod theme;

use rune::{BackdropBlur, Color, El, Icon, Shadow, Spring, SystemMaterial, col, el, icon, text};

use crate::ui::theme::{Theme, metric, type_};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    Normal,
    Prominent,
}

pub fn button(key: &'static str, label: &'static str, kind: ButtonKind, t: &Theme) -> El {
    let (fill, hover, press, ink) = match kind {
        ButtonKind::Normal => (t.fill2, t.fill, t.fill.alpha(t.fill.a * 1.8), t.label),
        ButtonKind::Prominent => (t.accent, t.accent.alpha(0.88), t.accent.alpha(0.76), t.on_accent),
    };
    rune::row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .h(metric::CONTROL_H)
        .min_w(metric::HIT)
        .px(12.0)
        .center()
        .radius(metric::CONTROL_RADIUS)
        .continuous_corners()
        .fill(fill)
        .hover_fill(hover)
        .press_fill(press)
        .border(1.0, t.contrast_border)
        .child(
            text(label)
                .font(if kind == ButtonKind::Prominent {
                    type_::BODY_EMPHASIZED
                } else {
                    type_::BODY
                })
                .color(ink),
        )
}

pub fn switch(key: &'static str, label: &'static str, on: bool, t: &Theme) -> El {
    const W: f32 = 40.0;
    const H: f32 = 24.0;
    const KNOB_W: f32 = 24.0;
    const KNOB_H: f32 = 20.0;
    let knob = el()
        .key("knob")
        .size(KNOB_W, KNOB_H)
        .radius(KNOB_H / 2.0)
        .fill(Color::WHITE)
        .box_shadow(Shadow::core_animation(0.0, 1.0, 2.5, Color::BLACK.alpha(0.22)))
        .absolute(if on { W - KNOB_W - 2.0 } else { 2.0 }, 2.0);
    el().key(key)
        .role("switch")
        .label(label)
        .checked(on)
        .focusable(true)
        .size(W, H)
        .radius(H / 2.0)
        .fill(if on { t.accent } else { t.fill })
        .border(1.0, t.contrast_border)
        .motion(t.spring(Spring::new(0.28, 0.12)))
        .child(knob)
}

pub fn section(title: &'static str, t: &Theme) -> El {
    col()
        .w_full()
        .gap(8.0)
        .child(text(title).font(type_::HEADLINE).color(t.label).px(4.0))
}

pub fn group(t: &Theme) -> El {
    col()
        .w_full()
        .radius(metric::GROUP_RADIUS)
        .continuous_corners()
        .fill(if t.dark {
            Color::WHITE.alpha(0.03)
        } else {
            Color::BLACK.alpha(0.035)
        })
        .border(1.0, t.contrast_border)
}

pub fn row(label: &'static str, t: &Theme) -> El {
    rune::row()
        .w_full()
        .min_h(metric::FORM_ROW_H)
        .px(12.0)
        .gap(10.0)
        .items_center()
        .child(text(label).font(type_::BODY).color(t.label))
        .child(el().grow(1.0))
}

pub fn divider(t: &Theme) -> El {
    el().h(0.5).mx(12.0).fill(t.separator)
}

pub fn glass(element: El, radius: f32, t: &Theme) -> El {
    let element = element
        .radius(radius)
        .continuous_corners()
        .backdrop_blur(BackdropBlur::new(12.0).saturate(1.4))
        .fill(t.glass_fill)
        .border(if t.increase_contrast { 1.0 } else { 0.5 }, t.glass_rim);
    if t.dark {
        element
    } else {
        element.box_shadow(Shadow::core_animation(0.0, 1.0, 3.0, Color::BLACK.alpha(0.08)))
    }
}

pub fn system_glass(element: El, radius: f32, t: &Theme) -> El {
    element
        .radius(radius)
        .continuous_corners()
        .system_material(SystemMaterial::Glass)
        .fill(t.glass_fallback)
        .border(1.0, t.contrast_border)
}

pub fn glass_popover(element: El, t: &Theme) -> El {
    glass(element.padding(metric::POPOVER_INSET), metric::POPOVER_RADIUS, t)
}

pub fn bar_group(key: &'static str, label: &'static str, t: &Theme) -> El {
    glass(
        rune::row()
            .key(key)
            .label(label)
            .h(metric::BAR_H)
            .px(metric::BAR_INSET)
            .items_center(),
        metric::BAR_H / 2.0,
        t,
    )
}

pub fn bar_slot(key: &'static str, help: String, selected: bool, t: &Theme) -> El {
    el().key(key)
        .role("button")
        .label(key)
        .help(help)
        .checked(selected)
        .focusable(true)
        .size(metric::BAR_ITEM + 2.0, metric::BAR_ITEM)
        .center()
        .radius(metric::BAR_ITEM / 2.0)
        .fill(if selected { t.fill } else { Color::TRANSPARENT })
        .hover_fill(if selected { t.fill } else { t.fill3 })
        .press_fill(t.fill2)
        .press_scale(t.press_scale())
}

pub fn bar_button(key: &'static str, help: String, glyph: &'static Icon, selected: bool, t: &Theme) -> El {
    bar_slot(key, help, selected, t).child(icon(glyph, 16.0).color(t.label))
}

pub fn bar_prominent(key: &'static str, label: &'static str, t: &Theme) -> El {
    rune::row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .h(metric::BAR_H)
        .min_w(metric::BAR_H * 2.0)
        .px(18.0)
        .center()
        .radius(metric::BAR_H / 2.0)
        .continuous_corners()
        .fill(t.accent)
        .press_fill(t.accent.mix(Color::BLACK, 0.15))
        .press_scale(t.press_scale())
        .border(1.0, t.contrast_border)
        .child(text(label).font(type_::BODY_EMPHASIZED).color(t.on_accent))
}

pub fn bar_divider(t: &Theme) -> El {
    el().size(1.0, 16.0).mx(4.0).fill(t.separator)
}
