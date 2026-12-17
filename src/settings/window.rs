use rune::{Color, El, el, row};

use super::{Root, change, footnote, segmented};
use crate::hub::window::{BACKDROP_ANGLE, backdrop_swatches};
use crate::prefs::{Prefs, WINDOW_PADDINGS};
use crate::ui;
use crate::ui::theme::{Theme, metric};

const SWATCH: f32 = 16.0;

pub(super) fn window_capture(p: &Prefs, t: &Theme) -> El {
    let backgrounds = [("Transparent", !p.window_backdrop), ("Backdrop", p.window_backdrop)];
    let mut group = ui::group(t)
        .child(
            ui::row("Include the window's shadow", t).child(
                ui::switch("window-shadow", "Include the window's shadow", p.window_shadow, t)
                    .on_press(|s: &mut Root| change(s, |p| p.window_shadow = !p.window_shadow)),
            ),
        )
        .child(ui::divider(t))
        .child(ui::row("Background", t).child(segmented(
            "window-background",
            "Background",
            &backgrounds,
            t,
            |s, i| change(s, |p| p.window_backdrop = i == 1),
        )));
    if p.window_backdrop {
        let paddings = WINDOW_PADDINGS.map(|v| (padding_choice(v), v == p.window_padding));
        group = group
            .child(ui::divider(t))
            .child(ui::row("Backdrop colour", t).child(swatches(p.window_backdrop_preset, t)))
            .child(ui::divider(t))
            .child(ui::row("Backdrop padding", t).child(segmented(
                "window-padding",
                "Backdrop padding",
                &paddings,
                t,
                |s, i| change(s, |p| p.window_padding = WINDOW_PADDINGS[i]),
            )));
    }
    ui::section("Window", t).child(group).child(footnote(
        "Capture Window keeps the window's rounded corners clear, so they take on whatever the image is placed on; JPEG fills them with white. A backdrop puts the window on a gradient with room around it, ready to share without opening the editor.",
        t,
    ))
}

fn swatches(chosen: usize, t: &Theme) -> El {
    row()
        .key("window-backdrop-colour")
        .role("radiogroup")
        .label("Backdrop colour")
        .gap(2.0)
        .children(backdrop_swatches().enumerate().map(|(i, (name, stops))| {
            let selected = i == chosen;
            let stops: Vec<(f32, Color)> = stops
                .into_iter()
                .map(|(at, [r, g, b])| (at, Color::srgba_u8(r, g, b, 255)))
                .collect();
            el().key(name)
                .role("radio")
                .label(name)
                .help(name)
                .checked(selected)
                .focusable(true)
                .size(metric::CONTROL_H, metric::CONTROL_H)
                .center()
                .radius(metric::CONTROL_H / 2.0)
                .hover_fill(t.fill3)
                .on_press(move |s: &mut Root| change(s, |p| p.window_backdrop_preset = i))
                .child(
                    el().size(SWATCH + 6.0, SWATCH + 6.0)
                        .center()
                        .radius(SWATCH / 2.0 + 3.0)
                        .border(2.0, if selected { t.accent } else { Color::TRANSPARENT })
                        .child(
                            el().size(SWATCH, SWATCH)
                                .radius(SWATCH / 2.0)
                                .linear_gradient(BACKDROP_ANGLE, stops)
                                .border(
                                    if t.increase_contrast { 1.0 } else { 0.5 },
                                    if t.increase_contrast {
                                        t.contrast_border
                                    } else {
                                        t.tertiary
                                    },
                                ),
                        ),
                )
        }))
}

fn padding_choice(points: f32) -> &'static str {
    match points as i32 {
        24 => "24",
        48 => "48",
        _ => "80",
    }
}

#[cfg(test)]
mod tests {
    use super::super::{WIDTH, view};
    use super::*;

    fn click(rt: &mut rune::Runtime<Root>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is on screen"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
    }

    #[test]
    fn the_window_look_is_chosen_in_general() {
        let env = rune::Env {
            system_dark: false,
            scale: 2.0,
        };
        let mut rt = rune::Runtime::new(Root::new(Prefs::default(), true), view, (WIDTH, 1600.0), env);
        rt.frame(0.0);
        assert!(
            rt.find("window-padding").is_none(),
            "no backdrop rows on a clear background"
        );
        click(&mut rt, "window-shadow");
        assert!(!rt.state.prefs.window_shadow);
        click(&mut rt, "window-background/Backdrop");
        assert!(rt.state.prefs.window_backdrop);
        click(&mut rt, "window-backdrop-colour/Mint");
        click(&mut rt, "window-padding/80");
        let p = &rt.state.prefs;
        assert_eq!((p.window_backdrop_preset, p.window_padding), (3, 80.0));
        click(&mut rt, "window-background/Transparent");
        assert!(!rt.state.prefs.window_backdrop);
        assert!(rt.find("window-backdrop-colour").is_none());
    }
}
