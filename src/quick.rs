//! Quick access: the floating thumbnails that appear in the corner after a capture. Hover one
//! for Copy and Save, drag it into another app as a file, or dismiss it.
//!
//! Each card is the capture itself, as content; its controls appear on hover as Liquid Glass
//! floating on the image (HIG › Materials).

use std::path::PathBuf;
use std::sync::Arc;

use rune::{Color, Cx, DragItem, El, Pixels, Shadow, Spring, SpringPair, SurfaceFit, Transition, col, el, icon, row, text};

use crate::shot::Shot;
use crate::theme::{Access, Theme, metric, type_};
use crate::{hub, icons, platform, toast, ui};

/// A card, in points, and its thumbnail at 2×.
pub const CARD: (f32, f32) = (216.0, 136.0);
/// The smallest a card gets, for a tall or wide capture: room for its controls.
pub const CARD_MIN: (f32, f32) = (176.0, 112.0);
pub const THUMB_PX: (u32, u32) = (432, 272);
/// Room around the stack for the cards' shadows.
pub const MARGIN: f32 = 24.0;
pub const GAP: f32 = 12.0;
pub const MAX_ITEMS: usize = 4;
/// The overlay's size: a column tall enough for `MAX_ITEMS` cards.
pub const SIZE: (f32, f32) = (CARD.0 + 2.0 * MARGIN, MAX_ITEMS as f32 * (CARD.1 + GAP) - GAP + 2.0 * MARGIN);

pub struct Item {
    pub id: u64,
    /// The capture's own pixels. A card shows as soon as its thumbnail is made, before anything
    /// is encoded, so at first this is all there is; and it stays for `KEEP_PIXELS` so Annotate
    /// opens at once. After that `png` stands in for it: a full-display capture is 16 to 60 MB
    /// as pixels and one or two as PNG, and a card can sit in the corner for hours.
    pub shot: Option<Shot>,
    pub thumb: Pixels,
    /// The capture as PNG, once it is encoded: what Copy puts on the clipboard.
    pub png: Option<Arc<Vec<u8>>>,
    /// Where the capture is on disk, once it is written: the save folder if `saved`, the cache
    /// otherwise.
    pub path: Option<PathBuf>,
    pub saved: bool,
    pub hover: bool,
    /// The card's size in points: the capture's own aspect ratio (see `card_size`).
    pub size: (f32, f32),
    /// Whether the capture is light overall, which sets the tone of the glass over it.
    pub bright: bool,
    /// The capture's pixels per point, which a PNG read back doesn't carry.
    scale: f32,
}

/// How long a card keeps its capture as pixels before leaving it to the PNG.
pub const KEEP_PIXELS: std::time::Duration = std::time::Duration::from_secs(20);

impl Item {
    /// A card for `shot`, with its thumbnail made here. Nothing is encoded yet: `Quick::encoded`
    /// and `Quick::written` fill those in as the worker gets to them.
    pub fn new(id: u64, shot: Shot) -> Item {
        let thumb = shot.thumbnail(THUMB_PX.0, THUMB_PX.1);
        let size = card_size(thumb.width, thumb.height);
        let bright = is_bright(&thumb.rgba);
        let pixels = Pixels::from_shared(thumb.width, thumb.height, thumb.rgba);
        Item { id, scale: shot.scale, shot: Some(shot), thumb: pixels, png: None, path: None, saved: false, hover: false, size, bright }
    }

    /// The capture's pixels: the ones kept, or the PNG read back.
    fn into_shot(self) -> Result<Shot, String> {
        match (self.shot, self.png) {
            (Some(shot), _) => Ok(shot),
            (None, Some(png)) => platform::decode_image(&png).map(|shot| Shot { scale: self.scale, ..shot }),
            (None, None) => Err("the capture is gone".into()),
        }
    }
}

#[derive(Default)]
pub struct Quick {
    /// Oldest first; the newest card sits at the bottom, nearest the corner.
    pub items: Vec<Item>,
}

impl Quick {
    pub fn push(&mut self, item: Item) {
        self.items.push(item);
        while self.items.len() > MAX_ITEMS {
            let old = self.items.remove(0);
            discard(&old);
        }
    }

    /// Card `id`'s capture is encoded. Returns whether the card is still there.
    pub fn encoded(&mut self, id: u64, png: Arc<Vec<u8>>) -> bool {
        self.items.iter_mut().find(|i| i.id == id).map(|item| item.png = Some(png)).is_some()
    }

    /// Card `id`'s capture is on disk at `path`. A card closed before its file was written
    /// left nothing to delete then, so an unsaved file goes now.
    pub fn written(&mut self, id: u64, path: PathBuf, saved: bool) {
        match self.items.iter_mut().find(|i| i.id == id) {
            Some(item) => (item.path, item.saved) = (Some(path), saved),
            None if !saved => remove_file(path),
            None => {}
        }
    }

    /// Card `id` has been up for `KEEP_PIXELS`: its PNG stands in for its pixels from here.
    pub fn release_pixels(&mut self, id: u64) {
        if let Some(item) = self.items.iter_mut().find(|i| i.id == id && i.png.is_some()) {
            item.shot = None;
        }
        crate::trace::mark_with(|| format!("card {id}: pixels let go; {} card(s) still hold theirs", self.items.iter().filter(|i| i.shot.is_some()).count()));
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

fn remove_file(path: PathBuf) {
    let _ = rune::task::spawn("glimp.discard", move || {
        let _ = std::fs::remove_file(path);
    });
}

/// An unsaved capture's cache file goes with its card.
fn discard(item: &Item) {
    if let (false, Some(path)) = (item.saved, &item.path) {
        remove_file(path.clone());
    }
}

fn copy(s: &mut Quick, id: u64) {
    if let Some(item) = s.take(id) {
        // Pressed before the encoder got to it (it takes milliseconds): encode here.
        let png = item.png.clone().ok_or(()).or_else(|()| item.shot.as_ref().ok_or(()).and_then(|shot| shot.png().map(Arc::new).map_err(|_| ())));
        let ok = png.is_ok_and(|png| platform::copy_png(&png));
        toast::show(if ok { toast::Kind::Done } else { toast::Kind::Error }, if ok { "Copied to clipboard" } else { "Couldn't copy" }.into());
        discard(&item);
    }
}

fn save(s: &mut Quick, id: u64) {
    let Some(item) = s.take(id) else { return };
    if let (true, Some(path)) = (item.saved, &item.path) {
        platform::reveal_in_finder(path);
        return;
    }
    let prefs = hub::prefs();
    let _ = rune::task::spawn("glimp.save", move || {
        let folder = prefs.save_dir.file_name().map_or_else(|| prefs.save_dir.display().to_string(), |n| n.to_string_lossy().into_owned());
        let saved = match item.path.clone() {
            // The cached file is already in the chosen format, unless it changed since the capture.
            Some(from) => {
                let format = crate::shot::Format::from_id(&from.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default());
                let to = crate::shot::default_path(&prefs.save_dir, &prefs.file_prefix, format);
                let moved = std::fs::create_dir_all(&prefs.save_dir).and_then(|()| std::fs::rename(&from, &to).or_else(|_| std::fs::copy(&from, &to).map(|_| ())));
                if moved.is_ok() {
                    let _ = std::fs::remove_file(&from);
                }
                moved.map_err(|e| e.to_string())
            }
            // Pressed before the file was written: write it where it belongs. The worker's
            // cache copy is deleted when it finds the card gone.
            None => item.into_shot().and_then(|shot| shot.save(&crate::shot::default_path(&prefs.save_dir, &prefs.file_prefix, prefs.format), prefs.format)),
        };
        match saved {
            Ok(()) => toast::show(toast::Kind::Done, format!("Saved to {folder}")),
            Err(err) => toast::show(toast::Kind::Error, format!("Couldn't save: {err}")),
        }
    });
}

fn edit(s: &mut Quick, id: u64) {
    let Some(item) = s.take(id) else { return };
    discard(&item);
    match item.shot {
        Some(shot) => hub::open_editor(shot),
        // Its pixels were let go: read the PNG back, off this thread.
        None => {
            let _ = rune::task::spawn("glimp.reopen", move || match item.into_shot() {
                Ok(shot) => hub::open_editor(shot),
                Err(err) => toast::show(toast::Kind::Error, format!("Couldn't open the capture: {err}")),
            });
        }
    }
}

fn close(s: &mut Quick, id: u64) {
    if let Some(item) = s.take(id) {
        discard(&item);
    }
}

/// The shape every card shares: a macOS 27 window's 16 pt continuous corner, so a thumbnail
/// reads as a little window of content, not a control.
const RADIUS: f32 = metric::WINDOW_RADIUS;
/// How far the round buttons sit in from the card's top corners.
const CORNER_INSET: f32 = 6.0;
/// The Copy and Save capsules: macOS's large control, a 28 pt capsule.
const PILL: (f32, f32) = (96.0, metric::CONTROL_LARGE_H);

/// The quick-access card's appearance: what Glimp's own theme says, with the controls' tone
/// following the capture beneath them, as small Liquid Glass elements flip light or dark with
/// their backdrop (WWDC25 "Meet Liquid Glass"). A bright capture gets light glass and dark labels;
/// a dark one, dark glass and light labels.
fn control_theme(t: &Theme, bright: bool) -> Theme {
    Theme::with_access(
        !bright,
        t.accent,
        Access { reduce_transparency: t.reduce_transparency, increase_contrast: t.increase_contrast, reduce_motion: t.reduce_motion },
    )
}

/// Liquid Glass over the capture: Glimp's in-window glass, which blurs the capture itself.
/// macOS's own glass would cut a hole through the capture to the desktop behind the overlay.
fn glass_control(element: El, radius: f32, t: &Theme) -> El {
    let body = t.glass_fill;
    let (hover, press) = if t.increase_contrast || t.reduce_transparency {
        (body, body)
    } else {
        (body.alpha((body.a + 0.14).min(1.0)), body.alpha((body.a - 0.04).max(0.0)))
    };
    let enter = if t.reduce_motion {
        Transition::opacity()
    } else {
        // Glass materializes: it swells into place on a brisk, barely bouncy spring.
        Transition::scale(0.9).springs(SpringPair::new(Spring::new(0.3, 0.12), Spring::new(0.2, 0.0)))
    };
    ui::glass(element.role("button").hit(), radius, t)
        .hover_fill(hover)
        .press_fill(press)
        .press_scale(t.press_scale())
        .transition(enter)
}

/// A text capsule on glass over the capture.
fn pill(key: String, label: &'static str, t: &Theme, on_press: impl Fn(&mut Quick) + 'static) -> El {
    glass_control(row().key(key).label(label).size(PILL.0, PILL.1).center(), PILL.1 / 2.0, t)
        .on_press(move |s: &mut Quick| on_press(s))
        .child(text(label).font(type_::BODY_EMPHASIZED).color(t.label))
}

/// A round glass button in a top corner of the capture, as large as the default hit target.
fn corner(key: String, label: &'static str, glyph: &'static rune::Icon, t: &Theme, on_press: impl Fn(&mut Quick) + 'static) -> El {
    glass_control(el().key(key).label(label).help(label).size(metric::HIT, metric::HIT).center(), metric::HIT / 2.0, t)
        .on_press(move |s: &mut Quick| on_press(s))
        .child(icon(glyph, 13.0).color(t.label))
}

/// One capture. The screenshot is the card: content, at its own aspect ratio, with a hairline
/// edge and a soft lift off the desktop (no glass of its own). Hovering shows Copy and Save,
/// with Close and Annotate in its top corners, as Liquid Glass controls floating on the image
/// (HIG › Materials: glass for controls, never content, and never glass on glass).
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
        // Under a capture with transparent edges (a window's rounded corners), the stage the
        // editor puts documents on.
        .fill(t.under_page)
        .child(el().key("pixels").absolute(0.0, 0.0).size(w, h).pixels_fit(&item.thumb, SurfaceFit::Fill).inert());
    // The hairline keeps a capture's own edge from melting into a desktop of the same colour;
    // under Increase Contrast it is a solid contrasting border.
    let edge = if t.increase_contrast {
        (1.0, t.contrast_border)
    } else {
        (0.5, if t.dark { Color::WHITE.alpha(0.2) } else { Color::BLACK.alpha(0.14) })
    };
    let hairline = el().absolute(0.0, 0.0).size(w, h).radius(RADIUS).continuous_corners().border(edge.0, edge.1).inert();
    let mut card = el()
        .key(format!("card-{id}"))
        .label("Screenshot")
        .hit()
        .size(w, h)
        .radius(RADIUS)
        .continuous_corners()
        // A contact shadow and a soft ambient lift, deeper in the dark (HIG: floating panels).
        .box_shadow(Shadow::core_animation(0.0, 1.0, 1.5, Color::BLACK.alpha(if t.dark { 0.3 } else { 0.12 })))
        .box_shadow(Shadow::core_animation(0.0, 8.0, 20.0, Color::BLACK.alpha(if t.dark { 0.36 } else { 0.2 })))
        .transition(if t.reduce_motion {
            Transition::opacity()
        } else {
            Transition::scale(0.92).springs(SpringPair::new(Spring::new(0.4, 0.15), Spring::new(0.25, 0.0)))
        })
        .on_hover_change(move |s: &mut Quick, on, _| {
            if let Some(item) = s.items.iter_mut().find(|i| i.id == id) {
                item.hover = on;
            }
        })
        .drag_out(move |s: &Quick| s.items.iter().find(|i| i.id == id).and_then(|i| i.path.clone()).map(|path| DragItem::new().file(path)))
        .child(image)
        .child(hairline);
    if item.hover {
        let c = control_theme(t, item.bright);
        // The capture dims a touch so its controls stand clear of it, without blurring it.
        let scrim = if item.bright { Color::BLACK.alpha(0.1) } else { Color::BLACK.alpha(0.2) };
        card = card.child(
            el().key("actions")
                .absolute(0.0, 0.0)
                .size(w, h)
                .transition(Transition::opacity())
                .child(el().absolute(0.0, 0.0).size(w, h).radius(RADIUS).continuous_corners().fill(scrim).inert())
                .child(
                    col()
                        .absolute(0.0, 0.0)
                        .size(w, h)
                        .center()
                        .gap(8.0)
                        .child(pill(format!("copy-{id}"), "Copy", &c, move |s| copy(s, id)))
                        .child(pill(format!("save-{id}"), "Save", &c, move |s| save(s, id))),
                )
                .child(corner(format!("close-{id}"), "Close", &icons::CLOSE, &c, move |s| close(s, id)).absolute(CORNER_INSET, CORNER_INSET))
                .child(
                    corner(format!("edit-{id}"), "Annotate", &icons::PENCIL, &c, move |s| edit(s, id))
                        .absolute(w - CORNER_INSET - metric::HIT, CORNER_INSET),
                ),
        );
    }
    card
}

/// A card's size: the capture's aspect ratio fitted into `CARD`, but never smaller than
/// `CARD_MIN`, so the controls fit (a narrow capture is cropped to fill, centred).
fn card_size(width: u32, height: u32) -> (f32, f32) {
    let (w, h) = (width.max(1) as f32, height.max(1) as f32);
    let k = (CARD.0 / w).min(CARD.1 / h);
    ((w * k).clamp(CARD_MIN.0, CARD.0).round(), (h * k).clamp(CARD_MIN.1, CARD.1).round())
}

/// Whether a capture is light overall: the mean of its pixels' luma, by coverage.
fn is_bright(rgba: &[u8]) -> bool {
    let (mut sum, mut weight) = (0.0f64, 0.0f64);
    // Every fourth pixel is plenty for a thumbnail.
    for px in rgba.chunks_exact(4).step_by(4) {
        let a = px[3] as f64 / 255.0;
        let luma = (0.2126 * px[0] as f64 + 0.7152 * px[1] as f64 + 0.0722 * px[2] as f64) / 255.0;
        sum += luma * a;
        weight += a;
    }
    weight > 0.0 && sum / weight > 0.6
}

/// Two sample cards for snapshots, the newer one hovered.
pub fn demo(s: &mut Quick) {
    if let Ok(shot) = crate::editor::render_demo() {
        for id in 1..=2 {
            let mut item = Item::new(id, shot.clone());
            item.hover = id == 2;
            s.items.push(item);
        }
    }
}

pub fn view(s: &Quick, cx: &mut Cx<Quick>) -> El {
    let t = Theme::of(cx);
    col().key("quick").w_full().h_full().justify_end().items_start().padding(MARGIN).gap(GAP).children(s.items.iter().map(|item| card(item, &t)))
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
        assert!(q.items[0].shot.is_some(), "nothing else holds the capture yet, so the pixels stay");
        let png = Arc::new(q.items[0].shot.as_ref().unwrap().png().unwrap());
        assert!(q.encoded(1, png) && !q.encoded(7, Arc::new(Vec::new())), "only a card that is still there takes it");
        q.release_pixels(1);
        assert!(q.items[0].shot.is_none() && q.items[0].png.is_some());
        let back = q.items.remove(0).into_shot().unwrap();
        assert_eq!((back.width, back.height, back.scale), (8, 6, 2.0), "the PNG reads back as the same capture, at its scale");
        assert!(back.rgba.iter().all(|&b| (b as i32 - 200).abs() <= 2));
    }

    #[test]
    fn a_file_written_after_its_card_closed_is_not_adopted() {
        let mut q = Quick::default();
        q.push(card(1));
        q.written(1, PathBuf::from("/nowhere/a.png"), true);
        assert_eq!((q.items[0].path.clone(), q.items[0].saved), (Some(PathBuf::from("/nowhere/a.png")), true));
        q.written(2, PathBuf::from("/nowhere/b.png"), true);
        assert_eq!(q.items.len(), 1, "no card appears for it");
    }

    #[test]
    fn brightness_follows_the_pixels() {
        assert!(is_bright(&[255u8; 64]));
        assert!(!is_bright(&[20, 20, 20, 255].repeat(16)));
        assert!(!is_bright(&[0u8; 64]));
    }
}
