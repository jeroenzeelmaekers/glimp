use std::path::PathBuf;
use std::sync::Arc;

use rune::{
    Color, Cx, DragItem, DragPayload, El, PayloadHover, Pixels, Shadow, Spring, SpringPair, SurfaceFit, Transition, Tx,
    col, el, icon, row, text,
};

use crate::capture::shot::Shot;
use crate::ui::theme::{Access, Theme, metric, type_};
use crate::ui::{self, icons};
use crate::{hub, platform};

pub const CARD: (f32, f32) = (216.0, 136.0);
pub const CARD_MIN: (f32, f32) = (176.0, 112.0);
pub const THUMB_PX: (u32, u32) = (432, 272);
pub const MARGIN: f32 = 24.0;
pub const GAP: f32 = 12.0;
pub const MAX_ITEMS: usize = 4;
pub const SWIPE_EDGE: f32 = MARGIN / 2.0;
pub const SIZE: (f32, f32) = (
    CARD.0 + 2.0 * MARGIN,
    MAX_ITEMS as f32 * (CARD.1 + GAP) - GAP + 2.0 * MARGIN,
);

pub struct Item {
    pub id: u64,
    pub shot: Option<Shot>,
    pub thumb: Pixels,
    pub png: Option<Arc<Vec<u8>>>,
    pub path: Option<PathBuf>,
    pub saved: bool,
    pub hover: bool,
    pub size: (f32, f32),
    pub bright: bool,
    pub swiping: bool,
    pub expired: bool,
    pub history: Option<PathBuf>,
    scale: f32,
}

struct Swipe(u64);

pub const KEEP_PIXELS: std::time::Duration = std::time::Duration::from_secs(20);

impl Item {
    pub fn new(id: u64, shot: Shot) -> Item {
        let thumb = shot.thumbnail(THUMB_PX.0, THUMB_PX.1);
        let size = card_size(thumb.width, thumb.height);
        let bright = is_bright(&thumb.rgba);
        let pixels = Pixels::from_shared(thumb.width, thumb.height, thumb.rgba);
        Item {
            id,
            scale: shot.scale,
            shot: Some(shot),
            thumb: pixels,
            png: None,
            path: None,
            saved: false,
            hover: false,
            size,
            bright,
            swiping: false,
            expired: false,
            history: None,
        }
    }

    fn into_shot(self) -> Result<Shot, String> {
        match (self.shot, self.png) {
            (Some(shot), _) => Ok(shot),
            (None, Some(png)) => platform::image::decode_image(&png).map(|shot| Shot {
                scale: self.scale,
                ..shot
            }),
            (None, None) => Err("the capture is gone".into()),
        }
    }
}

#[derive(Default)]
pub struct Quick {
    pub items: Vec<Item>,
    pub closed: Option<Item>,
}

impl Quick {
    pub fn push(&mut self, item: Item) {
        self.items.push(item);
        while self.items.len() > MAX_ITEMS {
            let old = self.items.remove(0);
            self.shelve(old);
        }
    }

    fn shelve(&mut self, mut item: Item) {
        (item.hover, item.expired) = (false, false);
        if item.png.is_some() {
            item.shot = None;
        }
        if let Some(old) = self.closed.replace(item) {
            discard(&old);
        }
    }

    pub fn restore(&mut self) -> bool {
        match self.closed.take() {
            Some(item) => {
                self.push(item);
                true
            }
            None => false,
        }
    }

    pub fn encoded(&mut self, id: u64, png: Arc<Vec<u8>>) -> bool {
        if let Some(item) = self.closed.as_mut().filter(|i| i.id == id) {
            (item.png, item.shot) = (Some(png), None);
            return true;
        }
        self.items
            .iter_mut()
            .find(|i| i.id == id)
            .map(|item| item.png = Some(png))
            .is_some()
    }

    pub fn written(&mut self, id: u64, path: PathBuf, saved: bool) {
        match self.items.iter_mut().chain(self.closed.as_mut()).find(|i| i.id == id) {
            Some(item) => (item.path, item.saved) = (Some(path), saved),
            None if !saved => remove_file(path),
            None => {}
        }
    }

    pub fn release_pixels(&mut self, id: u64) {
        if let Some(item) = self.items.iter_mut().find(|i| i.id == id && i.png.is_some()) {
            item.shot = None;
        }
        crate::diag::trace::mark_with(|| {
            format!(
                "card {id}: pixels let go; {} card(s) still hold theirs",
                self.items.iter().filter(|i| i.shot.is_some()).count()
            )
        });
    }

    fn swipe_over(&mut self, id: u64, x: f32) -> Option<DragItem> {
        let item = self.items.iter_mut().find(|i| i.id == id)?;
        item.swiping = x <= SWIPE_EDGE;
        let past = x > MARGIN + item.size.0;
        past.then(|| item.path.clone())
            .flatten()
            .map(|path| DragItem::new().file(path))
    }

    fn swipe_end(&mut self, id: u64, x: Option<f32>) {
        if x.is_some_and(|x| x <= SWIPE_EDGE) {
            close(self, id);
        } else if let Some(item) = self.items.iter_mut().find(|i| i.id == id) {
            item.swiping = false;
        }
    }

    pub fn expire(&mut self, id: u64) {
        let Some(item) = self.items.iter_mut().find(|i| i.id == id) else {
            return;
        };
        if item.hover {
            item.expired = true;
        } else {
            close(self, id);
        }
    }

    fn hovered(&mut self, id: u64, on: bool) {
        let Some(item) = self.items.iter_mut().find(|i| i.id == id) else {
            return;
        };
        item.hover = on;
        if !on && item.expired {
            close(self, id);
        }
    }

    fn take(&mut self, id: u64) -> Option<Item> {
        let at = self.items.iter().position(|i| i.id == id)?;
        let item = self.items.remove(at);
        if self.items.is_empty() {
            hub::quick_emptied();
        }
        Some(item)
    }
}

pub fn close_after(id: u64, seconds: u32) {
    if seconds == 0 {
        return;
    }
    let _ = rune::task::spawn_after(
        "glimp.quick-close",
        std::time::Duration::from_secs(seconds.into()),
        move || {
            if let Some(hub) = hub::get() {
                hub.quick.update(move |q, tx| {
                    q.expire(id);
                    tx.animated();
                });
            }
        },
    );
}

fn remove_file(path: PathBuf) {
    let _ = rune::task::spawn("glimp.discard", move || {
        let _ = std::fs::remove_file(path);
    });
}

fn discard(item: &Item) {
    if let (false, Some(path)) = (item.saved, &item.path) {
        remove_file(path.clone());
    }
}

fn copy(s: &mut Quick, id: u64) {
    if let Some(item) = s.take(id) {
        let png = item.png.clone().ok_or(()).or_else(|()| {
            item.shot
                .as_ref()
                .ok_or(())
                .and_then(|shot| shot.png().map(Arc::new).map_err(|_| ()))
        });
        let ok = png.is_ok_and(|png| platform::copy_png(&png));
        if ok {
            hub::toast_done("Copied to clipboard".into())
        } else {
            hub::toast_error("Couldn't copy".into())
        }
        discard(&item);
    }
}

fn save(s: &mut Quick, id: u64) {
    let Some(item) = s.take(id) else { return };
    if let (true, Some(path)) = (item.saved, &item.path) {
        platform::paths::reveal_in_finder(path);
        return;
    }
    let prefs = hub::prefs();
    let _ = rune::task::spawn("glimp.save", move || {
        let folder = prefs.save_dir.file_name().map_or_else(
            || prefs.save_dir.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        let saved = match item.path.clone() {
            Some(from) => {
                let format = crate::capture::shot::Format::from_id(
                    &from
                        .extension()
                        .map(|e| e.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                );
                let to = crate::capture::file::default_path(&prefs.save_dir, &prefs.file_prefix, format);
                let moved = std::fs::create_dir_all(&prefs.save_dir)
                    .and_then(|()| std::fs::rename(&from, &to).or_else(|_| std::fs::copy(&from, &to).map(|_| ())));
                if moved.is_ok() {
                    let _ = std::fs::remove_file(&from);
                }
                moved.map_err(|e| e.to_string())
            }
            None => item.into_shot().and_then(|shot| {
                shot.save(
                    &crate::capture::file::default_path(&prefs.save_dir, &prefs.file_prefix, prefs.format),
                    prefs.format,
                )
            }),
        };
        match saved {
            Ok(()) => hub::toast_done(format!("Saved to {folder}")),
            Err(err) => hub::toast_error(format!("Couldn't save: {err}")),
        }
    });
}

fn edit(s: &mut Quick, id: u64) {
    let Some(item) = s.take(id) else { return };
    discard(&item);
    let kept = item.history.clone();
    match item.shot {
        Some(shot) => {
            hub::open_editor(shot);
            crate::history::attach(kept);
        }
        None => {
            let _ = rune::task::spawn("glimp.reopen", move || match item.into_shot() {
                Ok(shot) => {
                    hub::open_editor(shot);
                    crate::history::attach(kept);
                }
                Err(err) => hub::toast_error(format!("Couldn't open the capture: {err}")),
            });
        }
    }
}

fn pin(s: &mut Quick, id: u64) {
    let Some(item) = s.take(id) else { return };
    discard(&item);
    let _ = rune::task::spawn("glimp.pin", move || match item.into_shot() {
        Ok(shot) => hub::pin(shot),
        Err(err) => hub::toast_error(format!("Couldn't pin the capture: {err}")),
    });
}

fn close(s: &mut Quick, id: u64) {
    if let Some(item) = s.take(id) {
        s.shelve(item);
    }
}

pub fn restore() {
    let Some(hub) = hub::get() else { return };
    hub.quick.show();
    hub.quick.update(|q, tx| {
        if q.restore() {
            tx.animated();
        } else {
            hub::toast_error("No closed thumbnail to restore".into());
            if q.items.is_empty() {
                hub::quick_emptied();
            }
        }
    });
}

const RADIUS: f32 = metric::WINDOW_RADIUS;
const CORNER_INSET: f32 = 6.0;
const PILL: (f32, f32) = (96.0, metric::CONTROL_LARGE_H);

fn control_theme(t: &Theme, bright: bool) -> Theme {
    Theme::with_access(
        !bright,
        t.accent,
        Access {
            reduce_transparency: t.reduce_transparency,
            increase_contrast: t.increase_contrast,
            reduce_motion: t.reduce_motion,
        },
    )
}

fn glass_control(element: El, radius: f32, t: &Theme) -> El {
    let body = t.glass_fill;
    let (hover, press) = if t.increase_contrast || t.reduce_transparency {
        (body, body)
    } else {
        (
            body.alpha((body.a + 0.14).min(1.0)),
            body.alpha((body.a - 0.04).max(0.0)),
        )
    };
    let enter = if t.reduce_motion {
        Transition::opacity()
    } else {
        Transition::scale(0.9).springs(SpringPair::new(Spring::new(0.3, 0.12), Spring::new(0.2, 0.0)))
    };
    ui::glass(element.role("button").hit(), radius, t)
        .hover_fill(hover)
        .press_fill(press)
        .press_scale(t.press_scale())
        .transition(enter)
}

fn pill(key: String, label: &'static str, t: &Theme, on_press: impl Fn(&mut Quick) + 'static) -> El {
    glass_control(
        row().key(key).label(label).size(PILL.0, PILL.1).center(),
        PILL.1 / 2.0,
        t,
    )
    .on_press(move |s: &mut Quick| on_press(s))
    .child(text(label).font(type_::BODY_EMPHASIZED).color(t.label))
}

fn corner(
    key: String,
    label: &'static str,
    glyph: &'static rune::Icon,
    t: &Theme,
    on_press: impl Fn(&mut Quick) + 'static,
) -> El {
    glass_control(
        el().key(key)
            .label(label)
            .help(label)
            .size(metric::HIT, metric::HIT)
            .center(),
        metric::HIT / 2.0,
        t,
    )
    .on_press(move |s: &mut Quick| on_press(s))
    .child(icon(glyph, 13.0).color(t.label))
}

fn card(item: &Item, t: &Theme) -> El {
    let id = item.id;
    let (w, h) = item.size;
    let image = el()
        .key(format!("image-{id}"))
        .absolute(0.0, 0.0)
        .size(w, h)
        .radius(RADIUS)
        .continuous_corners()
        .clip_rounded(RADIUS)
        .fill(t.under_page)
        .child(
            el().key("pixels")
                .absolute(0.0, 0.0)
                .size(w, h)
                .pixels_fit(&item.thumb, SurfaceFit::Fill)
                .inert(),
        );
    let edge = if t.increase_contrast {
        (1.0, t.contrast_border)
    } else {
        (
            0.5,
            if t.dark {
                Color::WHITE.alpha(0.2)
            } else {
                Color::BLACK.alpha(0.14)
            },
        )
    };
    let hairline = el()
        .absolute(0.0, 0.0)
        .size(w, h)
        .radius(RADIUS)
        .continuous_corners()
        .border(edge.0, edge.1)
        .inert();
    let mut card = el()
        .key(format!("card-{id}"))
        .label("Screenshot")
        .hit()
        .size(w, h)
        .radius(RADIUS)
        .continuous_corners()
        .box_shadow(Shadow::core_animation(
            0.0,
            1.0,
            1.5,
            Color::BLACK.alpha(if t.dark { 0.3 } else { 0.12 }),
        ))
        .box_shadow(Shadow::core_animation(
            0.0,
            8.0,
            20.0,
            Color::BLACK.alpha(if t.dark { 0.36 } else { 0.2 }),
        ))
        .layer_opacity(if item.swiping { 0.5 } else { 1.0 })
        .transition(if t.reduce_motion {
            Transition::opacity()
        } else if item.swiping {
            Transition::asymmetric(
                Transition::scale(0.92),
                Transition::offset(-(w + MARGIN), 0.0).fade_last(0.2),
            )
            .springs(SpringPair::new(Spring::new(0.4, 0.15), Spring::new(0.25, 0.0)))
        } else {
            Transition::scale(0.92).springs(SpringPair::new(Spring::new(0.4, 0.15), Spring::new(0.25, 0.0)))
        })
        .on_drag_payload(move |_: &Quick| Some(DragPayload::new(Swipe(id))))
        .on_hover_change(move |s: &mut Quick, on, _| s.hovered(id, on))
        .drag_out(move |s: &Quick| {
            s.items
                .iter()
                .find(|i| i.id == id)
                .and_then(|i| i.path.clone())
                .map(|path| DragItem::new().file(path))
        })
        .child(image)
        .child(hairline);
    if item.hover {
        let c = control_theme(t, item.bright);
        let scrim = if item.bright {
            Color::BLACK.alpha(0.1)
        } else {
            Color::BLACK.alpha(0.2)
        };
        card = card.child(
            el().key("actions")
                .absolute(0.0, 0.0)
                .size(w, h)
                .transition(Transition::opacity())
                .child(
                    el().absolute(0.0, 0.0)
                        .size(w, h)
                        .radius(RADIUS)
                        .continuous_corners()
                        .fill(scrim)
                        .inert(),
                )
                .child(
                    col()
                        .absolute(0.0, 0.0)
                        .size(w, h)
                        .center()
                        .gap(8.0)
                        .child(pill(format!("copy-{id}"), "Copy", &c, move |s| copy(s, id)))
                        .child(pill(format!("save-{id}"), "Save", &c, move |s| save(s, id))),
                )
                .child(
                    corner(format!("close-{id}"), "Close", &icons::CLOSE, &c, move |s| close(s, id))
                        .absolute(CORNER_INSET, CORNER_INSET),
                )
                .child(
                    corner(format!("edit-{id}"), "Annotate", &icons::PENCIL, &c, move |s| {
                        edit(s, id)
                    })
                    .absolute(w - CORNER_INSET - metric::HIT, CORNER_INSET),
                )
                .child(
                    corner(format!("pin-{id}"), "Pin", &icons::PIN, &c, move |s| pin(s, id))
                        .absolute(w - CORNER_INSET - metric::HIT, h - CORNER_INSET - metric::HIT),
                ),
        );
    }
    card
}

fn card_size(width: u32, height: u32) -> (f32, f32) {
    let (w, h) = (width.max(1) as f32, height.max(1) as f32);
    let k = (CARD.0 / w).min(CARD.1 / h);
    (
        (w * k).clamp(CARD_MIN.0, CARD.0).round(),
        (h * k).clamp(CARD_MIN.1, CARD.1).round(),
    )
}

fn is_bright(rgba: &[u8]) -> bool {
    let (mut sum, mut weight) = (0.0f64, 0.0f64);
    for px in rgba.as_chunks::<4>().0.iter().step_by(4) {
        let a = px[3] as f64 / 255.0;
        let luma = (0.2126 * px[0] as f64 + 0.7152 * px[1] as f64 + 0.0722 * px[2] as f64) / 255.0;
        sum += luma * a;
        weight += a;
    }
    weight > 0.0 && sum / weight > 0.6
}

pub fn demo(s: &mut Quick, shot: Shot) {
    for id in 1..=2 {
        let mut item = Item::new(id, shot.clone());
        item.hover = id == 2;
        s.items.push(item);
    }
}

fn swipe_hover(s: &mut Quick, hover: &PayloadHover, tx: &mut Tx) {
    let Some(&Swipe(id)) = hover.downcast_ref::<Swipe>() else {
        return;
    };
    match hover.point() {
        Some(point) => {
            if let Some(file) = s.swipe_over(id, point.x) {
                tx.handoff_drag_out(file);
            }
        }
        None => {
            if let Some(item) = s.items.iter_mut().find(|i| i.id == id) {
                item.swiping = false;
            }
        }
    }
    tx.animated();
}

pub fn view(s: &Quick, cx: &mut Cx<Quick>) -> El {
    let t = Theme::of(cx);
    col()
        .key("quick")
        .w_full()
        .h_full()
        .accepts_payload(|_: &Quick, payload| payload.is::<Swipe>())
        .on_payload_hover(swipe_hover)
        .on_payload_drop(|s: &mut Quick, payload, point, tx| {
            if let Some(&Swipe(id)) = payload.downcast_ref::<Swipe>() {
                s.swipe_end(id, Some(point.x));
                tx.animated();
            }
        })
        .justify_end()
        .items_start()
        .padding(MARGIN)
        .gap(GAP)
        .children(s.items.iter().map(|item| card(item, &t)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_keeps_the_capture_aspect_within_bounds() {
        assert_eq!(card_size(432, 270), (216.0, 135.0));
        assert_eq!(card_size(1000, 100), (CARD.0, CARD_MIN.1));
        assert_eq!(card_size(100, 1000), (CARD_MIN.0, CARD.1));
        assert_eq!(card_size(0, 0), (CARD.1.max(CARD_MIN.0), CARD.1));
    }

    fn card(id: u64) -> Item {
        Item::new(id, Shot::new(8, 6, vec![200; 8 * 6 * 4], 2.0))
    }

    #[test]
    fn a_card_lets_its_pixels_go_once_there_is_a_png_to_stand_in() {
        let mut q = Quick::default();
        q.push(card(1));
        q.release_pixels(1);
        assert!(
            q.items[0].shot.is_some(),
            "nothing else holds the capture yet, so the pixels stay"
        );
        let png = Arc::new(q.items[0].shot.as_ref().unwrap().png().unwrap());
        assert!(
            q.encoded(1, png) && !q.encoded(7, Arc::new(Vec::new())),
            "only a card that is still there takes it"
        );
        q.release_pixels(1);
        assert!(q.items[0].shot.is_none() && q.items[0].png.is_some());
        let back = q.items.remove(0).into_shot().unwrap();
        assert_eq!(
            (back.width, back.height, back.scale),
            (8, 6, 2.0),
            "the PNG reads back as the same capture, at its scale"
        );
        assert!(back.rgba.iter().all(|&b| (b as i32 - 200).abs() <= 2));
    }

    #[test]
    fn a_file_written_after_its_card_closed_is_not_adopted() {
        let mut q = Quick::default();
        q.push(card(1));
        q.written(1, PathBuf::from("/nowhere/a.png"), true);
        assert_eq!(
            (q.items[0].path.clone(), q.items[0].saved),
            (Some(PathBuf::from("/nowhere/a.png")), true)
        );
        q.written(2, PathBuf::from("/nowhere/b.png"), true);
        assert_eq!(q.items.len(), 1, "no card appears for it");
    }

    #[test]
    fn the_last_closed_card_comes_back() {
        let mut q = Quick::default();
        assert!(!q.restore(), "nothing closed yet");
        q.push(card(1));
        q.push(card(2));
        close(&mut q, 1);
        close(&mut q, 2);
        assert!(q.items.is_empty());
        assert!(q.restore());
        assert_eq!(
            q.items.iter().map(|i| i.id).collect::<Vec<_>>(),
            [2],
            "only the most recent"
        );
        assert!(!q.restore());
    }

    #[test]
    fn a_card_pushed_out_by_a_new_one_can_come_back() {
        let mut q = Quick::default();
        for id in 1..=MAX_ITEMS as u64 + 1 {
            q.push(card(id));
        }
        assert_eq!(q.closed.as_ref().map(|i| i.id), Some(1));
        q.written(1, PathBuf::from("/nowhere/a.png"), true);
        assert_eq!(
            q.closed.as_ref().and_then(|i| i.path.clone()),
            Some(PathBuf::from("/nowhere/a.png")),
            "a closed card still takes its file"
        );
    }

    #[test]
    fn a_card_swiped_to_the_screen_edge_closes() {
        let mut q = Quick::default();
        q.push(card(1));
        q.items[0].path = Some(PathBuf::from("/nowhere/a.png"));
        assert!(q.swipe_over(1, 60.0).is_none(), "still over the card");
        assert!(!q.items[0].swiping);
        assert!(q.swipe_over(1, 2.0).is_none());
        assert!(q.items[0].swiping, "at the edge it shows it will go");
        q.swipe_end(1, Some(40.0));
        assert!(
            !q.items[0].swiping && q.items.len() == 1,
            "let go away from the edge, it stays"
        );
        q.swipe_end(1, Some(2.0));
        assert!(q.items.is_empty(), "let go at the edge, it closes");
    }

    #[test]
    fn a_card_dragged_away_from_the_edge_becomes_a_file_drag() {
        let mut q = Quick::default();
        q.push(card(1));
        let past = MARGIN + q.items[0].size.0 + 1.0;
        assert!(q.swipe_over(1, past).is_none(), "no file yet, nothing to carry");
        q.items[0].path = Some(PathBuf::from("/nowhere/a.png"));
        assert!(q.swipe_over(1, past).is_some());
    }

    #[test]
    fn a_swipe_in_the_live_view_closes_the_card() {
        let mut q = Quick::default();
        q.push(card(1));
        let mut rt = rune::Runtime::new(
            q,
            view,
            SIZE,
            rune::Env {
                system_dark: false,
                scale: 2.0,
            },
        );
        rt.frame(0.0);
        let (x, y) = rt.find("card-1").expect("the card is on screen");
        rt.pointer_down(x, y);
        rt.pointer_move(x - 40.0, y);
        rt.frame(1.0 / 60.0);
        rt.pointer_move(1.0, y);
        rt.frame(2.0 / 60.0);
        rt.pointer_up(1.0, y);
        rt.frame(3.0 / 60.0);
        assert!(rt.state.items.is_empty());
    }

    #[test]
    fn an_expired_card_closes_unless_the_pointer_is_on_it() {
        let mut q = Quick::default();
        q.push(card(1));
        q.push(card(2));
        q.expire(1);
        assert_eq!(q.items.iter().map(|i| i.id).collect::<Vec<_>>(), [2]);
        q.hovered(2, true);
        q.expire(2);
        assert_eq!(q.items.len(), 1, "a card under the pointer waits");
        q.hovered(2, false);
        assert!(q.items.is_empty(), "and closes once the pointer leaves");
        q.expire(7);
    }

    #[test]
    fn brightness_follows_the_pixels() {
        assert!(is_bright(&[255u8; 64]));
        assert!(!is_bright(&[20, 20, 20, 255].repeat(16)));
        assert!(!is_bright(&[0u8; 64]));
    }
}
