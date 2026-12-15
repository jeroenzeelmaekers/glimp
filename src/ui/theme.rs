use std::sync::OnceLock;

use rune::{Color, Cx, Spring, TextStyle};

use crate::platform::appearance::{self, SystemColors};

#[derive(Clone, Copy)]
pub struct Theme {
    pub dark: bool,
    pub reduce_transparency: bool,
    pub increase_contrast: bool,
    pub reduce_motion: bool,
    pub accent: Color,
    pub on_accent: Color,
    pub window: Color,
    pub control_background: Color,
    pub under_page: Color,
    pub sidebar: Color,
    pub label: Color,
    pub secondary: Color,
    pub tertiary: Color,
    pub separator: Color,
    pub fill: Color,
    pub fill2: Color,
    pub fill3: Color,
    pub fill4: Color,
    pub red: Color,
    pub glass_fill: Color,
    pub glass_rim: Color,
    pub glass_fallback: Color,
    pub contrast_border: Color,
}

fn color([r, g, b, a]: [f32; 4]) -> Color {
    let u8 = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color::srgba_u8(u8(r), u8(g), u8(b), u8(a))
}

fn system(dark: bool, high_contrast: bool) -> &'static SystemColors {
    static CACHE: [OnceLock<SystemColors>; 4] = [OnceLock::new(), OnceLock::new(), OnceLock::new(), OnceLock::new()];
    CACHE[dark as usize + 2 * high_contrast as usize].get_or_init(|| appearance::system_colors(dark, high_contrast))
}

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
            (_, true) => (
                if dark {
                    Color::BLACK.alpha(0.86)
                } else {
                    Color::WHITE.alpha(0.92)
                },
                if dark {
                    Color::WHITE.alpha(0.9)
                } else {
                    Color::BLACK.alpha(0.85)
                },
            ),
            (true, false) => (
                window.alpha(0.96),
                if dark {
                    Color::WHITE.alpha(0.14)
                } else {
                    Color::BLACK.alpha(0.12)
                },
            ),
            _ => (
                if dark {
                    Color::WHITE.alpha(0.1)
                } else {
                    Color::WHITE.alpha(0.82)
                },
                if dark {
                    Color::WHITE.alpha(0.06)
                } else {
                    Color::BLACK.alpha(0.06)
                },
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
            contrast_border: if a.increase_contrast {
                if dark {
                    Color::WHITE.alpha(0.9)
                } else {
                    Color::BLACK.alpha(0.85)
                }
            } else {
                Color::TRANSPARENT
            },
            accent,
            on_accent: Color::WHITE,
            window,
            control_background: color(s.control_background),
            under_page: color(s.under_page_background),
            sidebar: if dark {
                Color::srgba_u8(50, 50, 50, 255)
            } else {
                Color::srgba_u8(236, 236, 236, 255)
            },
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

    pub fn spring(&self, spring: Spring) -> Spring {
        if self.reduce_motion { Spring::NONE } else { spring }
    }

    pub fn press_scale(&self) -> f32 {
        if self.reduce_motion { 1.0 } else { 0.96 }
    }
}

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

pub mod metric {
    pub const CONTROL_H: f32 = 24.0;
    pub const CONTROL_LARGE_H: f32 = 28.0;
    pub const CONTROL_XL_H: f32 = 36.0;
    pub const CONTROL_RADIUS: f32 = 6.0;
    pub const HIT_MIN: f32 = 20.0;
    pub const HIT: f32 = 28.0;
    pub const FORM_ROW_H: f32 = 40.0;
    pub const GROUP_RADIUS: f32 = 12.0;
    pub const WINDOW_MARGIN: f32 = 20.0;
    pub const WINDOW_RADIUS: f32 = 16.0;
    pub const POPOVER_RADIUS: f32 = 20.0;
    pub const POPOVER_INSET: f32 = 13.0;
    pub const BAR_H: f32 = 36.0;
    pub const BAR_INSET: f32 = 4.0;
    pub const BAR_ITEM: f32 = BAR_H - 2.0 * BAR_INSET;
    pub const BAR_GAP: f32 = 8.0;
    pub const fn concentric(outer: f32, inset: f32) -> f32 {
        if outer > inset { outer - inset } else { 0.0 }
    }
}
