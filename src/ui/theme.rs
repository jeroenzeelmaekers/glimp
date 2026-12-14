//! Colours, type and metrics from Apple's Human Interface Guidelines for macOS 26 and 27
//! (Liquid Glass).
//!
//! Colours are AppKit's dynamic system colours, read from the system for the light and dark
//! appearance and their Increase Contrast variants (HIG › Color: don't hard-code system colour
//! values), so they follow the macOS release. The accent is the user's own, through `Cx::accent`.
//!
//! The theme also carries the three display accommodations Liquid Glass has to answer to
//! (HIG › Accessibility, WWDC25 "Meet Liquid Glass"): Reduce Transparency makes glass frosty and
//! close to opaque, Increase Contrast makes it predominantly black or white with a contrasting
//! border, and Reduce Motion drops elastic movement for fades. System glass
//! (`SystemMaterial::Glass`) adapts by itself; everything Glimp draws reads these flags.

use std::sync::OnceLock;

use rune::{Color, Cx, Spring, TextStyle};

use crate::platform::appearance::{self, SystemColors};

#[derive(Clone, Copy)]
pub struct Theme {
    pub dark: bool,
    /// System Settings › Accessibility › Display.
    pub reduce_transparency: bool,
    pub increase_contrast: bool,
    pub reduce_motion: bool,
    /// `controlAccentColor`: the accent people chose in System Settings.
    pub accent: Color,
    /// Text on an accent-filled control.
    pub on_accent: Color,
    /// `windowBackgroundColor`.
    pub window: Color,
    /// `controlBackgroundColor`: behind lists and text fields.
    pub control_background: Color,
    /// `underPageBackgroundColor`: behind a document, as the editor's stage.
    pub under_page: Color,
    /// The sidebar material's look where the material itself can't show (headless snapshots).
    pub sidebar: Color,
    /// `labelColor` and its quieter levels. Glimp stops at `tertiary`: `quaternaryLabelColor`
    /// is too faint over glass (HIG › Materials).
    pub label: Color,
    pub secondary: Color,
    pub tertiary: Color,
    /// `separatorColor`.
    pub separator: Color,
    /// `systemFillColor` through `quaternarySystemFillColor`: fills for controls and grouped
    /// boxes, strongest first.
    pub fill: Color,
    pub fill2: Color,
    pub fill3: Color,
    pub fill4: Color,
    /// `systemRedColor`, for destructive actions and errors.
    pub red: Color,
    /// Liquid Glass drawn by Glimp itself (in-window, over its own content): the body tint over
    /// the blur and the rim. Under Reduce Transparency
    /// the body is near-opaque; under Increase Contrast the rim is a solid contrasting line.
    pub glass_fill: Color,
    pub glass_rim: Color,
    /// The fallback fill behind `SystemMaterial::Glass`, which shows wherever the native glass
    /// can't (headless snapshots, opaque windows, past the material cap). Tuned to read like
    /// regular glass over an average desktop.
    pub glass_fallback: Color,
    /// The contrasting border Increase Contrast puts around glass and controls; transparent
    /// otherwise.
    pub contrast_border: Color,
}

fn color([r, g, b, a]: [f32; 4]) -> Color {
    // AppKit hands back sRGB-encoded components; Rune's colours are linear.
    let u8 = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color::srgba_u8(u8(r), u8(g), u8(b), u8(a))
}

fn system(dark: bool, high_contrast: bool) -> &'static SystemColors {
    static CACHE: [OnceLock<SystemColors>; 4] = [OnceLock::new(), OnceLock::new(), OnceLock::new(), OnceLock::new()];
    CACHE[dark as usize + 2 * high_contrast as usize].get_or_init(|| appearance::system_colors(dark, high_contrast))
}

/// The display accommodations a theme follows.
#[derive(Clone, Copy, Default)]
pub struct Access {
    pub reduce_transparency: bool,
    pub increase_contrast: bool,
    pub reduce_motion: bool,
}

impl Theme {
    pub fn with_access(dark: bool, accent: Color, a: Access) -> Theme {
        let s = system(dark, a.increase_contrast);
        let window = color(s.window_background);
        let (glass_fill, glass_rim) = match (a.reduce_transparency, a.increase_contrast) {
            // Increase Contrast: predominantly black or white, a contrasting border, no sheen.
            (_, true) => (
                if dark { Color::BLACK.alpha(0.86) } else { Color::WHITE.alpha(0.92) },
                if dark { Color::WHITE.alpha(0.9) } else { Color::BLACK.alpha(0.85) },
            ),
            // Reduce Transparency: frosted until it is all but opaque.
            (true, false) => (window.alpha(0.96), if dark { Color::WHITE.alpha(0.14) } else { Color::BLACK.alpha(0.12) }),
            // As Finder's and System Settings' toolbar glass measures on macOS 27: a flat lift
            // of white over the content (9–13 % in dark), a barely-there rim, and no sheen.
            _ => (
                if dark { Color::WHITE.alpha(0.1) } else { Color::WHITE.alpha(0.82) },
                if dark { Color::WHITE.alpha(0.06) } else { Color::BLACK.alpha(0.06) },
            ),
        };
        let glass_fallback = if a.increase_contrast {
            glass_fill
        } else if dark {
            Color::srgba_u8(40, 40, 44, if a.reduce_transparency { 250 } else { 228 })
        } else {
            Color::srgba_u8(246, 246, 248, if a.reduce_transparency { 252 } else { 232 })
        };
        Theme {
            dark,
            reduce_transparency: a.reduce_transparency,
            increase_contrast: a.increase_contrast,
            reduce_motion: a.reduce_motion,
            glass_fill,
            glass_rim,
            glass_fallback,
            contrast_border: if a.increase_contrast { if dark { Color::WHITE.alpha(0.9) } else { Color::BLACK.alpha(0.85) } } else { Color::TRANSPARENT },
            accent,
            on_accent: Color::WHITE,
            window,
            control_background: color(s.control_background),
            under_page: color(s.under_page_background),
            sidebar: if dark { Color::srgba_u8(50, 50, 50, 255) } else { Color::srgba_u8(236, 236, 236, 255) },
            label: color(s.label),
            secondary: color(s.secondary_label),
            tertiary: color(s.tertiary_label),
            separator: color(s.separator),
            fill: color(s.fill),
            fill2: color(s.secondary_fill),
            fill3: color(s.tertiary_fill),
            fill4: color(s.quaternary_fill),
            red: color(s.red),
        }
    }

    pub fn of<S>(cx: &Cx<S>) -> Theme {
        let mut access = Access {
            reduce_transparency: cx.system_reduced_transparency(),
            increase_contrast: cx.system_increased_contrast(),
            reduce_motion: cx.is_reduced_motion(),
        };
        // Debug builds: `GLIMP_ACCESS=rt,ic,rm` turns the accommodations on, so headless
        // snapshots (`--snap`) can show them.
        if cfg!(debug_assertions) {
            if let Ok(flags) = std::env::var("GLIMP_ACCESS") {
                for flag in flags.split(',') {
                    match flag.trim() {
                        "rt" => access.reduce_transparency = true,
                        "ic" => access.increase_contrast = true,
                        "rm" => access.reduce_motion = true,
                        _ => {}
                    }
                }
            }
        }
        Theme::with_access(cx.system_dark(), cx.accent(), access)
    }

    /// A spring for movement, or none under Reduce Motion (HIG › Motion: replace movement
    /// with fades). Rune already turns travel into a jump under Reduce Motion; this is for the
    /// springs Glimp picks itself.
    pub fn spring(&self, spring: Spring) -> Spring {
        if self.reduce_motion { Spring::NONE } else { spring }
    }

    /// How far a pressed glass control shrinks: Liquid Glass's give under a click, none under
    /// Reduce Motion.
    pub fn press_scale(&self) -> f32 {
        if self.reduce_motion { 1.0 } else { 0.96 }
    }
}

/// macOS's built-in text styles (HIG › Typography › macOS built-in text styles). SF Pro's
/// size-specific tracking comes from the font's own `trak` table, as AppKit applies it.
pub mod type_ {
    use super::TextStyle;

    pub const TITLE3: TextStyle = TextStyle::new(15.0, 400.0).lh(20.0);
    pub const TITLE3_EMPHASIZED: TextStyle = TextStyle::new(15.0, 590.0).lh(20.0);
    pub const HEADLINE: TextStyle = TextStyle::new(13.0, 700.0).lh(16.0);
    pub const BODY: TextStyle = TextStyle::new(13.0, 400.0).lh(16.0);
    pub const BODY_EMPHASIZED: TextStyle = TextStyle::new(13.0, 590.0).lh(16.0);
    pub const CALLOUT: TextStyle = TextStyle::new(12.0, 400.0).lh(15.0);
    pub const SUBHEADLINE: TextStyle = TextStyle::new(11.0, 400.0).lh(14.0);
}

/// Control and window metrics, as macOS 27's AppKit lays them out.
pub mod metric {
    /// Control heights by size (AppKit, macOS 26+): mini 16, small 20, regular 24, large 28
    /// (a capsule), extra large 36 (a capsule). Glimp uses regular and up.
    pub const CONTROL_H: f32 = 24.0;
    pub const CONTROL_LARGE_H: f32 = 28.0;
    pub const CONTROL_XL_H: f32 = 36.0;
    /// A rounded-rectangle control's corner at regular size; large and up are capsules.
    pub const CONTROL_RADIUS: f32 = 6.0;
    /// The smallest and the default hit target (HIG › Accessibility).
    pub const HIT_MIN: f32 = 20.0;
    pub const HIT: f32 = 28.0;
    pub const FORM_ROW_H: f32 = 40.0;
    pub const GROUP_RADIUS: f32 = 12.0;
    pub const WINDOW_MARGIN: f32 = 20.0;
    /// A window's corner on macOS 27, and what content corners near it are concentric with.
    pub const WINDOW_RADIUS: f32 = 16.0;
    /// A popover: regular glass, its corner, and its content inset.
    pub const POPOVER_RADIUS: f32 = 20.0;
    pub const POPOVER_INSET: f32 = 13.0;
    /// A toolbar group: a Liquid Glass capsule as tall as the unified toolbar's (36 pt in a
    /// 52 pt bar, 8 pt from its edges), holding its items with `BAR_INSET` around them so their
    /// corners are concentric with the capsule's (HIG › Toolbars). Neighbouring groups sit
    /// `BAR_GAP` apart, the spacing the system toolbar merges its glass at.
    pub const BAR_H: f32 = 36.0;
    pub const BAR_INSET: f32 = 4.0;
    pub const BAR_ITEM: f32 = BAR_H - 2.0 * BAR_INSET;
    pub const BAR_GAP: f32 = 8.0;
    /// The inner radius concentric with an outer shape: the outer radius less the inset.
    pub const fn concentric(outer: f32, inset: f32) -> f32 {
        if outer > inset { outer - inset } else { 0.0 }
    }
}
