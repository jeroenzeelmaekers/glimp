//! Controls drawn to the macOS 26/27 Human Interface Guidelines: push buttons, switches, grouped
//! form rows, and Liquid Glass (toolbar groups, popovers, floating panels). Each returns an `El`
//! the caller attaches its handler to.
//!
//! Glass rules kept here so every surface follows them (HIG › Materials, WWDC25 "Meet Liquid
//! Glass"): glass only on the control layer, never on content; never glass on glass (controls on
//! a glass surface are plain fills and labels); colour only on the background of the one primary
//! action; and every glass surface answers to Reduce Transparency, Increase Contrast and Reduce
//! Motion through the `Theme`.

pub mod icons;
pub mod theme;

use rune::{BackdropBlur, Color, El, Icon, Shadow, Spring, SystemMaterial, col, el, icon, text};

use crate::ui::theme::{Theme, metric, type_};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    /// A standard push button.
    Normal,
    /// The default action, filled with the accent colour. At most one or two per view.
    Prominent,
}

/// A regular-size push button: 24 pt tall with a 6 pt rounded-rectangle corner, as macOS 26+
/// draws mini to regular controls (only large and extra-large are capsules).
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
        .child(text(label).font(if kind == ButtonKind::Prominent { type_::BODY_EMPHASIZED } else { type_::BODY }).color(ink))
}

/// A switch: accent when on, with the knob sliding on a spring.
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

/// A titled section: a small heading above its content.
pub fn section(title: &'static str, t: &Theme) -> El {
    col().w_full().gap(8.0).child(text(title).font(type_::HEADLINE).color(t.label).px(4.0))
}

/// The rounded box that groups form rows, as System Settings draws it on macOS 27: a quiet fill
/// (white at 3 % over the window background in dark), no outline.
pub fn group(t: &Theme) -> El {
    col()
        .w_full()
        .radius(metric::GROUP_RADIUS)
        .continuous_corners()
        .fill(if t.dark { Color::WHITE.alpha(0.03) } else { Color::BLACK.alpha(0.035) })
        .border(1.0, t.contrast_border)
}

/// One form row: the label on the left, then the caller's controls pushed to the right.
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

/// The inset hairline between two rows of a group.
pub fn divider(t: &Theme) -> El {
    el().h(0.5).mx(12.0).fill(t.separator)
}

/// Liquid Glass inside a window, as AppKit draws a toolbar's glass over a window's content: the
/// content beneath frosted, a flat translucent lift over it, a hairline rim, and in light mode a
/// faint shadow; no sheen and no glow (measured from Finder and System Settings on macOS 27).
/// macOS's own glass can only show what's behind a window, so controls inside one draw theirs
/// here. Under Reduce Transparency the blur is skipped (Rune does that) and the body is near-
/// opaque; under Increase Contrast it is black or white with a contrasting border.
pub fn glass(element: El, radius: f32, t: &Theme) -> El {
    let element = element
        .radius(radius)
        .continuous_corners()
        .backdrop_blur(BackdropBlur::new(12.0).saturate(1.4))
        .fill(t.glass_fill)
        .border(if t.increase_contrast { 1.0 } else { 0.5 }, t.glass_rim);
    if t.dark { element } else { element.box_shadow(Shadow::core_animation(0.0, 1.0, 3.0, Color::BLACK.alpha(0.08))) }
}

/// The system's own Liquid Glass (`NSGlassEffectView`, regular style) behind `element`, for
/// surfaces over the desktop: overlays and the floating thumbnail. The glass brings its own
/// edge, light and shadow and adapts to the accessibility settings by itself; the theme adds
/// only the fallback fill (headless, opaque windows, past the material cap) and the Increase
/// Contrast border.
pub fn system_glass(element: El, radius: f32, t: &Theme) -> El {
    element.radius(radius).continuous_corners().system_material(SystemMaterial::Glass).fill(t.glass_fallback).border(1.0, t.contrast_border)
}

/// A popover inside an opaque window: in-window glass over the window's own content. System
/// glass would show the desktop behind the window, or only its fallback fill.
pub fn glass_popover(element: El, t: &Theme) -> El {
    glass(element.padding(metric::POPOVER_INSET), metric::POPOVER_RADIUS, t)
}

/// A group of toolbar items on Liquid Glass: a capsule whose items sit `BAR_INSET` inside it,
/// so their corners are concentric with its own.
pub fn bar_group(key: &'static str, label: &'static str, t: &Theme) -> El {
    glass(rune::row().key(key).label(label).h(metric::BAR_H).px(metric::BAR_INSET).items_center(), metric::BAR_H / 2.0, t)
}

/// An empty toolbar item: no bezel at rest, a fill on hover, press and selection. The caller
/// adds its glyph.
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

/// An icon-only toolbar item with a monochrome glyph: what a toolbar floats over is usually
/// colourful, so its labels stay label-coloured and a chosen item shows by its fill alone (HIG ›
/// Toolbars, HIG › Color).
pub fn bar_button(key: &'static str, help: String, glyph: &'static Icon, selected: bool, t: &Theme) -> El {
    bar_slot(key, help, selected, t).child(icon(glyph, 16.0).color(t.label))
}

/// The toolbar's one prominent action, on the trailing edge: a capsule filled with the accent
/// colour and a white label, as AppKit draws a prominent toolbar item (HIG › Color: colour the
/// background of the primary action, not its label). Flat, like Apple's: no sheen, no glow.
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

/// The thin rule between sub-groups inside a toolbar group.
pub fn bar_divider(t: &Theme) -> El {
    el().size(1.0, 16.0).mx(4.0).fill(t.separator)
}
