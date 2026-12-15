use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use rune::{
    App, AppHandle, AppSpec, Cx, El, Key, KeyEvent, Pixels, SurfaceFit, Tx, WindowHandle, WindowOptions, WindowSpec,
    el, icon, row,
};

use crate::capture::shot::Shot;
use crate::hub;
use crate::ui::theme::{Theme, metric};
use crate::ui::{self, icons};

pub const OPACITIES: [f32; 4] = [1.0, 0.75, 0.5, 0.25];
pub const MIN_SIZE: (f32, f32) = (80.0, 60.0);
pub const MAX_SIDE: f32 = 720.0;
const BAR_INSET: f32 = 8.0;

pub struct Pin {
    pub id: u64,
    pub pixels: Pixels,
    pub opacity: f32,
    pub locked: bool,
    pub hover: bool,
}

impl Pin {
    pub fn new(id: u64, shot: &Shot) -> Pin {
        Pin {
            id,
            pixels: Pixels::from_shared(shot.width, shot.height, shot.rgba.clone()),
            opacity: 1.0,
            locked: false,
            hover: false,
        }
    }

    pub fn fade(&mut self) -> f32 {
        let at = OPACITIES.iter().position(|o| *o == self.opacity).unwrap_or(0);
        self.opacity = OPACITIES[(at + 1) % OPACITIES.len()];
        self.opacity
    }
}

struct Pinned {
    id: u64,
    app: AppHandle<Pin>,
    window: WindowHandle,
}

static PINNED: Mutex<Vec<Pinned>> = Mutex::new(Vec::new());
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

pub fn window_size(points: (f32, f32)) -> (f32, f32) {
    let (w, h) = (points.0.max(1.0), points.1.max(1.0));
    let k = (MAX_SIDE / w.max(h)).min(1.0);
    ((w * k).max(MIN_SIZE.0).round(), (h * k).max(MIN_SIZE.1).round())
}

pub fn open(shot: Shot) {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let size = window_size(shot.point_size());
    let state = Pin::new(id, &shot);
    drop(shot);
    let mut options = WindowOptions::default();
    (options.borderless, options.always_on_top, options.resizable) = (true, true, true);
    options.min_size = Some(MIN_SIZE);
    let app = App::new(AppSpec {
        on_key: Some(on_key),
        ..AppSpec::without_init("Pinned Capture", size, view)
    })
    .srgb_blend(true)
    .window_options(options)
    .on_close(|s: &mut Pin, _| forget(s.id));
    let handle = app.handle();
    let window = rune::open_window(WindowSpec::from_app(format!("pin-{id}"), app).state(state));
    handle.update(move |_, tx| tx.set_window_aspect_ratio(Some(size)));
    window.focus();
    PINNED.lock().unwrap_or_else(|e| e.into_inner()).push(Pinned {
        id,
        app: handle,
        window,
    });
}

fn forget(id: u64) {
    PINNED.lock().unwrap_or_else(|e| e.into_inner()).retain(|p| p.id != id);
}

pub fn unlock_all() {
    for pinned in PINNED.lock().unwrap_or_else(|e| e.into_inner()).iter() {
        let _ = pinned.window.set_click_through(false);
        pinned.app.update(|s, _| s.locked = false);
    }
}

pub fn close_all() {
    for pinned in PINNED.lock().unwrap_or_else(|e| e.into_inner()).iter() {
        pinned.window.close();
    }
}

fn lock(s: &mut Pin) {
    let window = PINNED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .find(|p| p.id == s.id)
        .map(|p| p.window.clone());
    if let Some(window) = window
        && window.set_click_through(true).is_ok()
    {
        (s.locked, s.hover) = (true, false);
        hub::toast_done("Locked: unlock it from the menu bar".into());
    }
}

fn on_key(_: &mut Pin, ev: &KeyEvent, tx: &mut Tx) -> bool {
    match &ev.key {
        Key::Escape => {
            tx.close_window();
            true
        }
        _ => false,
    }
}

fn button(key: &'static str, label: &'static str, glyph: &'static rune::Icon, t: &Theme) -> El {
    el().key(key)
        .role("button")
        .label(label)
        .help(label)
        .size(metric::HIT, metric::HIT)
        .center()
        .hover_fill(t.fill)
        .radius(metric::HIT / 2.0)
        .child(icon(glyph, 13.0).color(t.label))
}

fn toolbar(t: &Theme) -> El {
    ui::glass(
        row()
            .key("pin-bar")
            .gap(2.0)
            .padding(2.0)
            .child(
                button("pin-close", "Close", &icons::CLOSE, t).on_press(|_: &mut Pin, tx: &mut Tx| tx.close_window()),
            )
            .child(
                button("pin-opacity", "Change Opacity", &icons::DROPLET, t).on_press(|s: &mut Pin, tx: &mut Tx| {
                    let opacity = s.fade();
                    tx.set_window_opacity(opacity);
                }),
            )
            .child(button("pin-lock", "Lock and Click Through", &icons::LOCK, t).on_press(|s: &mut Pin| lock(s))),
        metric::HIT / 2.0 + 2.0,
        t,
    )
    .absolute(BAR_INSET, BAR_INSET)
    .transition(rune::Transition::opacity())
}

pub fn view(s: &Pin, cx: &mut Cx<Pin>) -> El {
    let t = Theme::of(cx);
    let mut root = el()
        .key("pin")
        .label("Pinned capture")
        .w_full()
        .h_full()
        .fill(t.under_page)
        .on_hover_change(|s: &mut Pin, on, _| s.hover = on)
        .child(
            el().key("pin-image")
                .w_full()
                .h_full()
                .pixels_fit(&s.pixels, SurfaceFit::Fit)
                .window_drag_only(),
        );
    if s.hover && !s.locked {
        root = root.child(toolbar(&t));
    }
    root
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pin() -> Pin {
        Pin::new(1, &Shot::new(8, 6, vec![200; 8 * 6 * 4], 2.0))
    }

    #[test]
    fn a_pin_opens_at_the_capture_size_within_bounds() {
        assert_eq!(window_size((400.0, 300.0)), (400.0, 300.0));
        assert_eq!(window_size((1440.0, 900.0)), (720.0, 450.0));
        assert_eq!(window_size((20.0, 10.0)), MIN_SIZE);
        assert_eq!(window_size((0.0, 0.0)), MIN_SIZE);
    }

    #[test]
    fn opacity_steps_down_and_wraps() {
        let mut p = pin();
        let seen: Vec<f32> = (0..OPACITIES.len()).map(|_| p.fade()).collect();
        assert_eq!(seen, [0.75, 0.5, 0.25, 1.0]);
    }

    #[test]
    fn the_toolbar_shows_on_hover_until_locked() {
        let mut rt = rune::Runtime::new(
            pin(),
            view,
            (320.0, 200.0),
            rune::Env {
                system_dark: false,
                scale: 2.0,
            },
        );
        rt.frame(0.0);
        assert!(rt.find("pin-bar").is_none());
        rt.update(|s, _| s.hover = true);
        rt.frame(0.0);
        assert!(rt.find("pin-lock").is_some() && rt.find("pin-opacity").is_some());
        rt.update(|s, _| s.locked = true);
        rt.frame(0.0);
        assert!(
            rt.find("pin-bar").is_none(),
            "a locked pin takes no clicks, so it shows no buttons"
        );
    }
}
