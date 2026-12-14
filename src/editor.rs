//! The annotation editor: a capture on a stage under a toolbar and an options bar. Draw arrows,
//! shapes, highlights, text, numbered badges, redactions and a spotlight; select, move, resize
//! and delete them; crop; add a background; then copy or save at the capture's full resolution.

use rune::{
    Align, BackdropBlur, Color, Cx, El, FillRule, ImageFilter, Key, KeyEvent, LineCap, Phase, Pixels, Shadow, Shape, Side, Spring, SpringPair, TextEdit,
    TextStyle, Transition, Tx, Vec2, canvas, col, el, icon, row, text, text_input,
};

use crate::annot::{self, Annotation, Grab, PALETTE, Tool, WIDTHS};
use crate::render::{self, BACKDROPS, Backdrop, PADDINGS};
use crate::shot::Shot;
use crate::theme::{Theme, metric, type_};
use crate::{hub, icons, platform, toast, ui};

/// The unified toolbar's height on macOS 27: its 36 pt glass groups sit 8 pt from its edges.
/// The stage runs under it; the capture rests below it and scrolls under it when zoomed.
pub const TOOLBAR_H: f32 = 52.0;
/// Wide enough for the toolbar; short enough that a small capture isn't lost in it.
pub const MIN_SIZE: (f32, f32) = (900.0, 420.0);
pub const DEFAULT_SIZE: (f32, f32) = (1040.0, 760.0);
/// Room between the capture and the window's edges.
const STAGE_PAD: f32 = 24.0;
/// A crop smaller than this on either side is a slip, not a choice.
const MIN_CROP: f32 = 8.0;
/// How far from a handle's centre a press still takes it, in stage points: a 20 pt target, the
/// smallest the HIG allows, around a 10 pt handle.
const HANDLE_REACH: f32 = 10.0;

/// Everything undo restores: the marks, the crop and the background.
#[derive(Clone, Default, PartialEq)]
pub struct Doc {
    pub items: Vec<Annotation>,
    /// The part of the capture that is kept, in image points.
    pub crop: Option<[f32; 4]>,
    pub backdrop: Option<Backdrop>,
}

/// A redaction's pixels, computed once per shape and reused until it changes.
struct Patch {
    tool: Tool,
    rect: [f32; 4],
    /// Where the pixels go, in image points.
    place: [f32; 4],
    pixels: Pixels,
}

fn patch_for(shot: &Shot, ann: &Annotation) -> Option<Patch> {
    let rect = ann.rect();
    match ann.tool {
        Tool::Pixelate => {
            let (x, y, cols, rows, cells) = annot::mosaic(shot, rect);
            (cols > 0 && rows > 0).then(|| Patch {
                tool: ann.tool,
                rect,
                place: [x, y, cols as f32 * annot::PIXEL_CELL, rows as f32 * annot::PIXEL_CELL],
                pixels: Pixels::from_rgba(cols, rows, cells),
            })
        }
        Tool::Blur => annot::blurred(shot, rect).map(|([x, y, w, h], pixels)| Patch {
            tool: ann.tool,
            rect,
            place: [x as f32 / shot.scale, y as f32 / shot.scale, w as f32 / shot.scale, h as f32 / shot.scale],
            pixels: Pixels::from_rgba(w as u32, h as u32, pixels),
        }),
        _ => None,
    }
}

/// The editor's popovers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pop {
    /// Colour, stroke weight and fill.
    Style,
    Background,
}

/// What the pointer is doing between a press and its release.
#[derive(Clone, Copy, PartialEq)]
enum Action {
    None,
    Move { last: [f32; 2], changed: bool },
    Resize { grab: Grab, changed: bool },
    CropNew { anchor: [f32; 2] },
    CropMove { last: [f32; 2] },
    /// Dragging one edge of the crop: 0 left, 1 right, 2 top, 3 bottom.
    CropEdge { edge: usize },
}

pub struct Editor {
    pub shot: Option<Shot>,
    pixels: Pixels,
    pub tool: Tool,
    /// Indices into `PALETTE` and `WIDTHS`.
    pub color: usize,
    pub width: usize,
    /// New rectangles and ellipses are solid.
    pub fill: bool,
    pub doc: Doc,
    undo_stack: Vec<Doc>,
    redo_stack: Vec<Doc>,
    /// One slot per item of `doc.items`.
    patches: Vec<Option<Patch>>,
    /// The annotation being dragged out.
    draft: Option<Annotation>,
    draft_patch: Option<Patch>,
    /// The Select tool's selection: an index into `doc.items`.
    pub selected: Option<usize>,
    action: Action,
    /// The Crop tool's rectangle, before it is applied.
    pub crop_draft: Option<[f32; 4]>,
    /// The text annotation being typed, and its field.
    typing: Option<Annotation>,
    field: TextEdit,
    /// The window's title: what is being edited, in a few words.
    pub title: String,
    /// The open popover, if any.
    pub popover: Option<Pop>,
    /// Stage points per image point; `None` fits the capture to the window.
    pub zoom: Option<f32>,
    /// How far the zoomed capture is moved from the centre of the stage, in stage points.
    pub pan: [f32; 2],
    /// The size of the stage below the toolbar, from its last layout: what zooming about a
    /// point and panning need. Stage points are measured from this area's top-left corner.
    stage_size: (f32, f32),
}

pub fn init() -> Editor {
    Editor {
        shot: None,
        pixels: Pixels::new(),
        tool: Tool::Arrow,
        color: 0,
        width: 1,
        fill: false,
        doc: Doc::default(),
        undo_stack: Vec::new(),
        redo_stack: Vec::new(),
        patches: Vec::new(),
        draft: None,
        draft_patch: None,
        selected: None,
        action: Action::None,
        crop_draft: None,
        typing: None,
        field: TextEdit::new(""),
        title: "Screenshot".into(),
        popover: None,
        zoom: None,
        pan: [0.0, 0.0],
        stage_size: (0.0, 0.0),
    }
}

impl Editor {
    /// Start editing `shot`, discarding the previous session.
    pub fn load(&mut self, shot: Shot) {
        self.load_titled(shot, "Screenshot".into());
    }

    /// `load`, with the window's title: a capture's time, or an opened file's name.
    pub fn load_titled(&mut self, shot: Shot, title: String) {
        let (tool, color, width, fill) = (self.tool, self.color, self.width, self.fill);
        *self = init();
        self.title = title;
        // Tool settings carry over between captures; a half-finished crop does not.
        (self.tool, self.color, self.width, self.fill) = (if tool == Tool::Crop { Tool::Arrow } else { tool }, color, width, fill);
        self.pixels = Pixels::from_shared(shot.width, shot.height, shot.rgba.clone());
        self.shot = Some(shot);
    }

    /// The window closed: let go of the capture, its previews and its history, which would
    /// otherwise stay in memory (tens of megabytes for a full display) until the next capture
    /// is opened. Tool settings stay, as they do between captures.
    pub fn unload(&mut self) {
        let (tool, color, width, fill) = (self.tool, self.color, self.width, self.fill);
        *self = init();
        (self.tool, self.color, self.width, self.fill) = (if tool == Tool::Crop { Tool::Arrow } else { tool }, color, width, fill);
    }

    fn image_size(&self) -> (f32, f32) {
        self.shot.as_ref().map_or((1.0, 1.0), Shot::point_size)
    }

    /// The part of the image on the stage: all of it while cropping, otherwise the crop.
    pub fn view_rect(&self) -> [f32; 4] {
        let (iw, ih) = self.image_size();
        match self.doc.crop {
            Some(crop) if self.tool != Tool::Crop => crop,
            _ => [0.0, 0.0, iw, ih],
        }
    }

    /// Remember the document as it is, so the change about to be made can be undone.
    fn checkpoint(&mut self) {
        self.undo_stack.push(self.doc.clone());
        self.redo_stack.clear();
    }

    /// Bring the redaction previews in line with the document.
    fn sync(&mut self) {
        let Some(shot) = &self.shot else { return };
        self.patches.resize_with(self.doc.items.len(), || None);
        for (slot, ann) in self.patches.iter_mut().zip(&self.doc.items) {
            let fresh = slot.as_ref().is_some_and(|p| p.tool == ann.tool && p.rect == ann.rect());
            if !fresh {
                *slot = patch_for(shot, ann);
            }
        }
        if self.selected.is_some_and(|i| i >= self.doc.items.len()) {
            self.selected = None;
        }
    }

    fn place(&mut self, ann: Annotation) {
        self.checkpoint();
        self.doc.items.push(ann);
        self.sync();
    }

    /// Finish the text being typed: it becomes an annotation unless it is empty.
    pub fn commit_text(&mut self) {
        if let Some(mut ann) = self.typing.take() {
            ann.text = std::mem::take(&mut self.field.text).trim_end().to_string();
            self.field = TextEdit::new("");
            if !ann.is_degenerate() {
                // Editing an existing text already took its checkpoint when it was lifted out.
                self.doc.items.push(ann);
                self.sync();
                // Left selected, so its colour and size can be changed straight away.
                self.selected = Some(self.doc.items.len() - 1);
            }
        }
    }

    /// Lift text `i` out of the document and back into the field, to change what it says.
    /// One undo step puts it back as it was.
    fn edit_text(&mut self, i: usize, tx: &mut Tx) {
        self.checkpoint();
        let ann = self.doc.items.remove(i);
        self.patches.remove(i);
        self.selected = None;
        self.action = Action::None;
        self.field = TextEdit::new(ann.text.as_str());
        self.typing = Some(ann);
        tx.focus("typing", false);
    }

    /// The selected annotation, if it is text.
    fn selected_text(&self) -> Option<usize> {
        self.selected.filter(|i| self.doc.items.get(*i).is_some_and(|a| a.tool == Tool::Text))
    }

    pub fn undo(&mut self) {
        if self.typing.take().is_some() {
            self.field = TextEdit::new("");
        }
        if let Some(previous) = self.undo_stack.pop() {
            self.redo_stack.push(std::mem::replace(&mut self.doc, previous));
            self.after_history();
        }
    }

    pub fn redo(&mut self) {
        if let Some(next) = self.redo_stack.pop() {
            self.undo_stack.push(std::mem::replace(&mut self.doc, next));
            self.after_history();
        }
    }

    fn after_history(&mut self) {
        self.selected = None;
        self.action = Action::None;
        if self.tool == Tool::Crop {
            self.crop_draft = Some(self.doc.crop.unwrap_or_else(|| self.full()));
        }
        self.sync();
    }

    fn full(&self) -> [f32; 4] {
        let (iw, ih) = self.image_size();
        [0.0, 0.0, iw, ih]
    }

    pub fn set_tool(&mut self, tool: Tool) {
        self.commit_text();
        self.draft = None;
        // Going to Select keeps what is selected; a drawing tool starts with nothing held.
        if tool != Tool::Select {
            self.selected = None;
        }
        self.crop_draft = (tool == Tool::Crop).then(|| self.doc.crop.unwrap_or_else(|| self.full()));
        self.tool = tool;
    }

    /// Keep what the crop rectangle holds, and go back to selecting.
    pub fn apply_crop(&mut self) {
        if let Some(draft) = self.crop_draft {
            let crop = (draft != self.full()).then_some(draft);
            if crop != self.doc.crop {
                self.checkpoint();
                self.doc.crop = crop;
            }
        }
        self.set_tool(Tool::Select);
    }

    pub fn delete_selected(&mut self) {
        if let Some(i) = self.selected.take() {
            self.checkpoint();
            self.doc.items.remove(i);
            self.patches.remove(i);
        }
    }

    pub fn duplicate_selected(&mut self) {
        if let Some(i) = self.selected {
            let mut copy = self.doc.items[i].clone();
            copy.translate([12.0, 12.0]);
            if copy.tool == Tool::Counter {
                copy.number = self.next_number();
            }
            self.place(copy);
            self.selected = Some(self.doc.items.len() - 1);
        }
    }

    pub fn nudge(&mut self, d: [f32; 2]) {
        if let Some(i) = self.selected {
            self.checkpoint();
            self.doc.items[i].translate(d);
            self.sync();
        }
    }

    /// Change the selected annotation, or nothing if there is none. Returns whether it did.
    fn restyle(&mut self, f: impl FnOnce(&mut Annotation)) -> bool {
        let Some(i) = self.selected else { return false };
        self.checkpoint();
        f(&mut self.doc.items[i]);
        true
    }

    fn set_color(&mut self, i: usize) {
        self.color = i;
        self.restyle(|a| a.color = PALETTE[i].1);
    }

    fn set_width(&mut self, i: usize) {
        self.width = i;
        self.restyle(|a| a.width = WIDTHS[i]);
    }

    fn toggle_fill(&mut self) {
        let selected = self.selected.map(|i| &self.doc.items[i]).filter(|a| a.tool.can_fill()).map(|a| a.filled);
        match selected {
            Some(filled) => {
                self.fill = !filled;
                self.restyle(|a| a.filled = !filled);
            }
            None => self.fill = !self.fill,
        }
    }

    fn set_backdrop(&mut self, f: impl FnOnce(Option<Backdrop>) -> Option<Backdrop>) {
        let next = f(self.doc.backdrop);
        if next != self.doc.backdrop {
            self.checkpoint();
            self.doc.backdrop = next;
        }
    }

    fn next_number(&self) -> u32 {
        self.doc.items.iter().filter(|a| a.tool == Tool::Counter).map(|a| a.number).max().unwrap_or(0) + 1
    }

    /// The annotation a press at `p` lands on: marks before the spotlight before redactions,
    /// and within a layer the one drawn last.
    fn hit(&self, p: [f32; 2], slop: f32) -> Option<usize> {
        (0..=2u8).rev().find_map(|layer| self.doc.items.iter().enumerate().rev().find(|(_, a)| a.tool.layer() == layer && a.hit(p, slop)).map(|(i, _)| i))
    }

    /// What export needs, with any text in progress committed first.
    fn snapshot(&mut self) -> Option<(Shot, Doc)> {
        self.commit_text();
        Some((self.shot.clone()?, self.doc.clone()))
    }
}

fn export(shot: &Shot, doc: &Doc) -> Result<Shot, String> {
    render::export(shot, &doc.items, doc.crop, doc.backdrop.as_ref())
}

/// The preferred window size for a capture of `points`: the capture at full size plus the
/// chrome, within sensible bounds.
pub fn window_size_for(points: (f32, f32)) -> (f32, f32) {
    (
        (points.0 + 2.0 * STAGE_PAD).clamp(MIN_SIZE.0, 1440.0),
        (points.1 + 2.0 * STAGE_PAD + TOOLBAR_H).clamp(MIN_SIZE.1, 900.0),
    )
}

/// The zoom range, in stage points per image point.
pub const MIN_ZOOM: f32 = 0.1;
pub const MAX_ZOOM: f32 = 16.0;
/// One ⌘+ or ⌘− step.
const ZOOM_STEP: f32 = 1.25;

impl Editor {
    /// What the content currently is: the capture (or its crop) plus any background padding.
    fn content_size(&self) -> (f32, f32) {
        let [_, _, vw, vh] = self.view_rect();
        let pad = self.doc.backdrop.filter(|_| self.tool != Tool::Crop).map_or(0.0, |b| b.padding);
        (vw + 2.0 * pad, vh + 2.0 * pad)
    }

    /// The scale that fits the content in the stage as last laid out.
    fn fit(&self) -> f32 {
        let (w, h) = self.stage_size;
        let (cw, ch) = self.content_size();
        if w <= 0.0 || h <= 0.0 {
            return 1.0;
        }
        ((w - 2.0 * STAGE_PAD).max(1.0) / cw).min((h - 2.0 * STAGE_PAD).max(1.0) / ch).min(1.0)
    }

    /// The scale in use: the zoom, or the fit.
    pub fn scale(&self) -> f32 {
        self.zoom.unwrap_or_else(|| self.fit())
    }

    /// `pan` kept so the content can't be pushed off the stage: when it's larger than the stage
    /// it can move until its edge meets the stage's, and when smaller it stays centred.
    fn clamped_pan(&self, pan: [f32; 2], k: f32) -> [f32; 2] {
        let (cw, ch) = self.content_size();
        let (w, h) = self.stage_size;
        let room = |content: f32, stage: f32| ((content * k - stage) / 2.0 + STAGE_PAD).max(0.0);
        let (rx, ry) = (room(cw, w), room(ch, h));
        [pan[0].clamp(-rx, rx), pan[1].clamp(-ry, ry)]
    }

    /// Zoom to `k`, keeping the content under `at` (stage points) where it is.
    pub fn zoom_to(&mut self, k: f32, at: Option<[f32; 2]>) {
        let old = self.scale();
        let k = k.clamp(MIN_ZOOM, MAX_ZOOM);
        let (w, h) = self.stage_size;
        let at = at.unwrap_or([w / 2.0, h / 2.0]);
        // The content point under `at`, relative to the content's centre, stays under `at`.
        let centre = [w / 2.0 + self.pan[0], h / 2.0 + self.pan[1]];
        let u = [(at[0] - centre[0]) / old, (at[1] - centre[1]) / old];
        let pan = [at[0] - w / 2.0 - u[0] * k, at[1] - h / 2.0 - u[1] * k];
        self.zoom = Some(k);
        self.pan = self.clamped_pan(pan, k);
    }

    pub fn zoom_in(&mut self) {
        self.zoom_to(self.scale() * ZOOM_STEP, None);
    }

    pub fn zoom_out(&mut self) {
        self.zoom_to(self.scale() / ZOOM_STEP, None);
    }

    /// Actual size: one image point to one screen point.
    pub fn actual_size(&mut self) {
        self.zoom = Some(1.0);
        self.pan = self.clamped_pan(self.pan, 1.0);
    }

    pub fn zoom_to_fit(&mut self) {
        self.zoom = None;
        self.pan = [0.0, 0.0];
    }

    /// Move the zoomed content by `d` stage points.
    fn pan_by(&mut self, d: [f32; 2]) -> bool {
        let k = self.scale();
        let next = self.clamped_pan([self.pan[0] + d[0], self.pan[1] + d[1]], k);
        let moved = next != self.pan;
        self.pan = next;
        moved
    }
}

/// How much the content is scaled to fit the stage: never above 1.
pub fn fit_scale(content: (f32, f32), window: (f32, f32)) -> f32 {
    let room = ((window.0 - 2.0 * STAGE_PAD).max(1.0), (window.1 - TOOLBAR_H - 2.0 * STAGE_PAD).max(1.0));
    (room.0 / content.0).min(room.1 / content.1).min(1.0)
}

fn folder_name(dir: &std::path::Path) -> String {
    dir.file_name().map_or_else(|| dir.display().to_string(), |n| n.to_string_lossy().into_owned())
}

pub fn copy(s: &mut Editor) {
    let Some((shot, doc)) = s.snapshot() else { return };
    std::thread::spawn(move || match export(&shot, &doc).and_then(|flat| flat.png()) {
        Ok(png) => {
            if let Some(hub) = hub::get() {
                hub.root.update(move |_, _| {
                    platform::copy_png(&png);
                });
            }
            toast::show(toast::Kind::Done, "Copied to clipboard".into());
        }
        Err(err) => toast::show(toast::Kind::Error, format!("Couldn't copy: {err}")),
    });
}

/// Exports and writes to `path`, in the format its extension names.
fn save_to(shot: Shot, doc: Doc, path: std::path::PathBuf) {
    let format = crate::shot::Format::from_id(&path.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default());
    std::thread::spawn(move || match export(&shot, &doc).and_then(|flat| flat.save(&path, format)) {
        Ok(()) => toast::show(toast::Kind::Done, format!("Saved to {}", path.parent().map_or_else(String::new, folder_name))),
        Err(err) => toast::show(toast::Kind::Error, format!("Couldn't save: {err}")),
    });
}

pub fn save(s: &mut Editor, tx: &mut Tx) {
    let Some((shot, doc)) = s.snapshot() else { return };
    let prefs = hub::prefs();
    save_to(shot, doc, crate::shot::default_path(&prefs.save_dir, &prefs.file_prefix, prefs.format));
    tx.close_window();
}

pub fn save_as(s: &mut Editor, tx: &mut Tx) {
    s.commit_text();
    let prefs = hub::prefs();
    let options = rune::FileDialogOptions {
        title: "Save Screenshot".into(),
        directory: Some(prefs.save_dir.clone()),
        file_name: Some(crate::shot::file_name(&prefs.file_prefix, &platform::timestamp(), prefs.format)),
        // The chosen format first; the extension picked decides the format written.
        filters: std::iter::once(prefs.format)
            .chain(crate::shot::Format::ALL.into_iter().filter(|f| *f != prefs.format))
            .map(|f| (format!("{} image", f.label()), vec![f.extension().to_string()]))
            .collect(),
        ..Default::default()
    };
    tx.save_file(options, |s: &mut Editor, result, tx: &mut Tx| {
        if let (Ok(Some(path)), Some((shot, doc))) = (result, s.snapshot()) {
            save_to(shot, doc, path);
            tx.close_window();
        }
    });
}

pub fn on_key(s: &mut Editor, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let step = if ev.mods.shift { 10.0 } else { 1.0 };
    match &ev.key {
        Key::Command(c) => match c.to_ascii_lowercase() {
            'z' if ev.mods.shift => s.redo(),
            'z' => s.undo(),
            'c' => copy(s),
            's' if ev.mods.shift => save_as(s, tx),
            's' => save(s, tx),
            'd' => s.duplicate_selected(),
            '=' | '+' => s.zoom_in(),
            '-' => s.zoom_out(),
            '0' => s.actual_size(),
            '9' => s.zoom_to_fit(),
            'w' => tx.close_window(),
            _ => return false,
        },
        Key::Enter if s.tool == Tool::Crop => s.apply_crop(),
        Key::Enter if s.typing.is_none() && s.selected_text().is_some() => {
            let i = s.selected_text().expect("checked by the guard");
            s.edit_text(i, tx);
        }
        Key::Escape if s.popover.is_some() => s.popover = None,
        Key::Escape if s.typing.is_some() => s.commit_text(),
        Key::Escape if s.tool == Tool::Crop => s.set_tool(Tool::Select),
        Key::Escape if s.selected.is_some() => s.selected = None,
        Key::Backspace | Key::Delete if s.selected.is_some() => s.delete_selected(),
        Key::Left if s.selected.is_some() => s.nudge([-step, 0.0]),
        Key::Right if s.selected.is_some() => s.nudge([step, 0.0]),
        Key::Up if s.selected.is_some() => s.nudge([0.0, -step]),
        Key::Down if s.selected.is_some() => s.nudge([0.0, step]),
        Key::Text(t) if s.typing.is_none() && !ev.mods.cmd && !ev.mods.ctrl => {
            let mut chars = t.chars();
            match (chars.next().and_then(Tool::for_key), chars.next()) {
                (Some(tool), None) => s.set_tool(tool),
                _ => return false,
            }
        }
        _ => return false,
    }
    true
}

fn rgb(c: [u8; 3]) -> Color {
    Color::srgb_u8(c[0], c[1], c[2])
}

/// Maps image points to stage points: `k` stage points per image point, from `origin`.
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

/// Every vector mark as one shape, in stage points: the spotlight's dimming, then the marks.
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
                let (shaft_end, head) = annot::arrow(a.a, a.b, a.width);
                shape.line(m.pt(a.a), m.pt(shaft_end), w, LineCap::Round, c).fill(m.all(&head), c)
            }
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

fn text_style(a: &Annotation, k: f32) -> TextStyle {
    let size = a.font_size();
    TextStyle::new(size * k, 700.0).lh(render::line_height(size) * k)
}

/// The parts of an annotation that aren't strokes: text and counter badges.
fn mark_el(a: &Annotation, i: usize, m: Map) -> Option<El> {
    let k = m.k;
    match a.tool {
        Tool::Text => {
            let [x, y] = m.pt(a.a);
            Some(text(a.text.as_str()).key(format!("text-{i}")).font(text_style(a, k)).color(rgb(a.color)).absolute(x, y).inert())
        }
        Tool::Counter => {
            let r = a.counter_radius() * k;
            let [x, y] = m.pt(a.a);
            let ink = if render::counter_ink(a.color) > 0.5 { Color::WHITE } else { Color::BLACK };
            Some(
                el().key(format!("counter-{i}"))
                    .absolute(x - r, y - r)
                    .size(r * 2.0, r * 2.0)
                    .radius(r)
                    .center()
                    .fill(rgb(a.color))
                    .inert()
                    .child(text(a.number.to_string()).font(TextStyle::new(a.counter_radius() * 1.05 * k, 700.0)).color(ink)),
            )
        }
        _ => None,
    }
}

fn patch_el(p: &Patch, i: usize, m: Map) -> El {
    let [x, y, w, h] = m.rect(p.place);
    let patch = el().key(format!("patch-{i}")).absolute(x, y).size(w, h).pixels(&p.pixels).inert();
    if p.tool == Tool::Pixelate { patch.image_filter(ImageFilter::Nearest) } else { patch }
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

/// The outline and resize handles around the selected annotation.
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
    out.extend(a.handles().into_iter().enumerate().map(|(i, p)| handle(format!("handle-{i}"), m.pt(p), t, true)));
    out
}

/// The crop rectangle: everything outside it under a scrim, a white hairline with a dark one
/// outside it so the edge shows on any image, and a handle on each corner and each edge.
fn crop_chrome(draft: [f32; 4], m: Map, stage: (f32, f32), scale: f32, t: &Theme) -> Vec<El> {
    let [x, y, w, h] = m.rect(draft);
    // A content-layer scrim, not glass: plain black, a little past Apple's 35 % dimming so the
    // part being cut away reads as gone (more under Increase Contrast).
    let scrim = Color::BLACK.alpha(if t.increase_contrast { 0.6 } else { 0.45 });
    let dim = |key: &'static str, x: f32, y: f32, w: f32, h: f32| el().key(key).absolute(x, y).size(w.max(0.0), h.max(0.0)).fill(scrim).inert();
    let mut out = vec![
        dim("crop-top", 0.0, 0.0, stage.0, y),
        dim("crop-bottom", 0.0, y + h, stage.0, stage.1 - y - h),
        dim("crop-left", 0.0, y, x, h),
        dim("crop-right", x + w, y, stage.0 - x - w, h),
        el().key("crop-outline").absolute(x - 1.0, y - 1.0).size(w + 2.0, h + 2.0).border(1.0, Color::BLACK.alpha(0.35)).inert(),
        el().key("crop").absolute(x, y).size(w, h).border(1.0, Color::WHITE).inert(),
    ];
    let corners = [[x, y], [x + w, y], [x + w, y + h], [x, y + h]];
    out.extend(corners.into_iter().enumerate().map(|(i, p)| handle(format!("crop-handle-{i}"), p, t, false)));
    // The whole of an edge can be dragged; the handle at its middle says so.
    let edges = [[x, y + h / 2.0], [x + w, y + h / 2.0], [x + w / 2.0, y], [x + w / 2.0, y + h]];
    out.extend(edges.into_iter().enumerate().map(|(i, p)| handle(format!("crop-edge-{i}"), p, t, false)));
    // The size it will export at, in pixels, just inside the bottom edge: a readout floating
    // over the image, so a small capsule of glass (it holds text, so regular glass) with
    // tabular digits.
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

fn corners_of([x, y, w, h]: [f32; 4]) -> [[f32; 2]; 4] {
    [[x, y], [x + w, y], [x + w, y + h], [x, y + h]]
}

fn nearest(points: &[[f32; 2]], p: [f32; 2], within: f32) -> Option<usize> {
    points.iter().enumerate().map(|(i, h)| (i, annot::dist(*h, p))).filter(|(_, d)| *d <= within).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i)
}

/// Take hold of the selected annotation at `p`: one of its handles, to resize it, or (when
/// `body`) the mark itself, to move it. Returns whether the press landed on it.
fn grab_selected(s: &mut Editor, p: [f32; 2], k: f32, body: bool) -> bool {
    let Some(sel) = s.selected else { return false };
    if let Some(i) = nearest(&s.doc.items[sel].handles(), p, HANDLE_REACH / k) {
        s.checkpoint();
        let grab = s.doc.items[sel].grab(i);
        s.action = Action::Resize { grab, changed: false };
        return true;
    }
    if body && s.doc.items[sel].hit(p, 5.0 / k) {
        s.checkpoint();
        s.action = Action::Move { last: p, changed: false };
        return true;
    }
    false
}

/// The pointer moved while it holds the selection: move or resize it.
fn adjust(s: &mut Editor, p: [f32; 2], shift: bool) {
    let Some(i) = s.selected else { return };
    match s.action {
        Action::Move { last, .. } => {
            s.doc.items[i].translate([p[0] - last[0], p[1] - last[1]]);
            s.action = Action::Move { last: p, changed: true };
        }
        Action::Resize { grab, .. } => {
            let ann = &mut s.doc.items[i];
            let anchor = if grab == Grab::A { ann.b } else { ann.a };
            ann.set_point(grab, if shift { annot::constrain(ann.tool, anchor, p) } else { p });
            s.action = Action::Resize { grab, changed: true };
        }
        _ => {}
    }
    s.sync();
}

/// The press that held the selection ended.
fn adjust_end(s: &mut Editor, cancelled: bool) {
    let changed = matches!(s.action, Action::Move { changed: true, .. } | Action::Resize { changed: true, .. });
    if matches!(s.action, Action::Move { .. } | Action::Resize { .. }) {
        if cancelled {
            let keep = s.selected;
            s.undo();
            s.redo_stack.pop();
            s.selected = keep;
        } else if !changed {
            // A plain click selected something but changed nothing: no undo step.
            s.undo_stack.pop();
        }
    }
    s.action = Action::None;
}

fn drag_select(s: &mut Editor, d: &rune::Drag, p: [f32; 2], k: f32, shift: bool, tx: &mut Tx) {
    match d.phase {
        Phase::Down => {
            s.commit_text();
            s.action = Action::None;
            // A handle of the current selection wins over whatever lies under it.
            if grab_selected(s, p, k, false) {
                return;
            }
            s.selected = s.hit(p, 5.0 / k);
            let Some(i) = s.selected else { return };
            if d.clicks >= 2 && s.doc.items[i].tool == Tool::Text {
                // Double-click: lift the text out of the document and back into the field.
                s.edit_text(i, tx);
                return;
            }
            s.checkpoint();
            s.action = Action::Move { last: p, changed: false };
        }
        Phase::Move => adjust(s, p, shift),
        Phase::Up => adjust_end(s, d.cancelled()),
    }
}

/// The edge of `rect` within `reach` of `p`: 0 left, 1 right, 2 top, 3 bottom. The nearest,
/// when a small rectangle has several in reach.
fn crop_edge_at([x, y, w, h]: [f32; 4], p: [f32; 2], reach: f32) -> Option<usize> {
    let (along_x, along_y) = (p[0] >= x - reach && p[0] <= x + w + reach, p[1] >= y - reach && p[1] <= y + h + reach);
    [(p[0] - x, along_y), (p[0] - x - w, along_y), (p[1] - y, along_x), (p[1] - y - h, along_x)]
        .into_iter()
        .enumerate()
        .filter(|(_, (off, along))| *along && off.abs() <= reach)
        .min_by(|a, b| a.1.0.abs().total_cmp(&b.1.0.abs()))
        .map(|(edge, _)| edge)
}

fn drag_crop(s: &mut Editor, d: &rune::Drag, p: [f32; 2], k: f32, shift: bool) {
    let full = s.full();
    let draft = s.crop_draft.unwrap_or(full);
    match d.phase {
        Phase::Down => {
            let corners = corners_of(draft);
            s.action = if let Some(i) = nearest(&corners, p, HANDLE_REACH / k) {
                Action::CropNew { anchor: corners[(i + 2) % 4] }
            } else if let Some(edge) = crop_edge_at(draft, p, HANDLE_REACH / k) {
                Action::CropEdge { edge }
            } else if draft != full && p[0] > draft[0] && p[0] < draft[0] + draft[2] && p[1] > draft[1] && p[1] < draft[1] + draft[3] {
                Action::CropMove { last: p }
            } else {
                Action::CropNew { anchor: p }
            };
        }
        Phase::Move => match s.action {
            Action::CropNew { anchor } => {
                let to = if shift { annot::constrain(Tool::Rect, anchor, p) } else { p };
                let to = [to[0].clamp(0.0, full[2]), to[1].clamp(0.0, full[3])];
                s.crop_draft = Some(annot::rect_of(anchor, to));
            }
            Action::CropEdge { edge } => {
                // The edge follows the pointer, as far as the image's own edge one way and
                // the smallest crop the other.
                let (x0, y0, x1, y1) = (draft[0], draft[1], draft[0] + draft[2], draft[1] + draft[3]);
                let (x0, y0, x1, y1) = match edge {
                    0 => (p[0].clamp(0.0, x1 - MIN_CROP), y0, x1, y1),
                    1 => (x0, y0, p[0].clamp(x0 + MIN_CROP, full[2]), y1),
                    2 => (x0, p[1].clamp(0.0, y1 - MIN_CROP), x1, y1),
                    _ => (x0, y0, x1, p[1].clamp(y0 + MIN_CROP, full[3])),
                };
                s.crop_draft = Some([x0, y0, x1 - x0, y1 - y0]);
            }
            Action::CropMove { last } => {
                let x = (draft[0] + p[0] - last[0]).clamp(0.0, full[2] - draft[2]);
                let y = (draft[1] + p[1] - last[1]).clamp(0.0, full[3] - draft[3]);
                s.crop_draft = Some([x, y, draft[2], draft[3]]);
                s.action = Action::CropMove { last: p };
            }
            _ => {}
        },
        Phase::Up => {
            if draft[2] < MIN_CROP || draft[3] < MIN_CROP {
                s.crop_draft = Some(s.doc.crop.unwrap_or(full));
            }
            s.action = Action::None;
        }
    }
}

/// Whether a drawing tool moves the selected mark when its body is dragged. Lines, outlines
/// and text do; areas (the highlighter, redactions, the spotlight), badges and pen strokes
/// don't, so the next one can be drawn over or beside the last. Their handles still resize
/// them, and the Select tool moves anything.
fn moves_in_place(tool: Tool) -> bool {
    matches!(tool, Tool::Arrow | Tool::Line | Tool::Rect | Tool::Ellipse | Tool::Text)
}

fn drag_draw(s: &mut Editor, d: &rune::Drag, p: [f32; 2], k: f32, shift: bool, tx: &mut Tx) {
    let Some(shot) = s.shot.clone() else { return };
    let (color, width) = (PALETTE[s.color].1, WIDTHS[s.width]);
    match d.phase {
        Phase::Down => {
            s.commit_text();
            s.action = Action::None;
            // What is already drawn stays editable without changing tool. Text is edited by a
            // double-click, or one click with the Text tool.
            if let Some(i) = s.hit(p, 5.0 / k).filter(|i| s.doc.items[*i].tool == Tool::Text && (s.tool == Tool::Text || d.clicks >= 2)) {
                s.edit_text(i, tx);
                return;
            }
            // The selected mark (the one just drawn, or one clicked) is resized by its handles
            // and moved by dragging it.
            let body = s.selected.is_some_and(|i| moves_in_place(s.doc.items[i].tool));
            if grab_selected(s, p, k, body) {
                return;
            }
            s.selected = None;
            match s.tool {
                Tool::Counter => {
                    let mut ann = Annotation::new(Tool::Counter, p, color, width);
                    ann.number = s.next_number();
                    s.place(ann);
                }
                Tool::Text => {
                    s.checkpoint();
                    s.typing = Some(Annotation::new(Tool::Text, p, color, width));
                    s.field = TextEdit::new("");
                    tx.focus("typing", false);
                }
                tool => {
                    let mut ann = Annotation::new(tool, p, color, width);
                    ann.filled = s.fill && tool.can_fill();
                    s.draft = Some(ann);
                    s.draft_patch = None;
                }
            }
        }
        Phase::Move => {
            if matches!(s.action, Action::Move { .. } | Action::Resize { .. }) {
                adjust(s, p, shift);
            } else if let Some(draft) = &mut s.draft {
                if draft.tool == Tool::Pen {
                    if draft.points.last().is_none_or(|last| annot::dist(*last, p) >= 0.75) {
                        draft.points.push(p);
                    }
                } else {
                    draft.b = if shift { annot::constrain(draft.tool, draft.a, p) } else { p };
                    s.draft_patch = patch_for(&shot, draft);
                }
            }
        }
        Phase::Up => {
            if matches!(s.action, Action::Move { .. } | Action::Resize { .. }) {
                adjust_end(s, d.cancelled());
                return;
            }
            s.draft_patch = None;
            if let Some(draft) = s.draft.take() {
                if d.cancelled() {
                    // Dropped.
                } else if draft.is_degenerate() {
                    // A click, not a drag: it picks what is under it, as the Select tool would.
                    s.selected = s.hit(p, 5.0 / k);
                } else {
                    // What was just drawn keeps its handles, to be put right at once.
                    let adjustable = !draft.handles().is_empty();
                    s.place(draft);
                    s.selected = adjustable.then(|| s.doc.items.len() - 1);
                }
            }
        }
    }
}

fn on_stage_drag(s: &mut Editor, d: &mut rune::Drag, tx: &mut Tx) {
    if s.shot.is_none() {
        return;
    }
    let [ox, oy, vw, _] = s.view_rect();
    let (iw, ih) = s.image_size();
    let k = (d.w / vw).max(0.001);
    let p = [(d.x / k + ox).clamp(0.0, iw), (d.y / k + oy).clamp(0.0, ih)];
    let shift = tx.mods().shift;
    tx.instant();
    match s.tool {
        Tool::Select => drag_select(s, d, p, k, shift, tx),
        Tool::Crop => drag_crop(s, d, p, k, shift),
        _ => drag_draw(s, d, p, k, shift, tx),
    }
}

fn stage(s: &Editor, t: &Theme, window: (f32, f32)) -> El {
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
    let k = s.zoom.unwrap_or_else(|| fit_scale((vw + 2.0 * pad, vh + 2.0 * pad), window));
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
        // Zoomed in far enough that one pixel covers two or more points, pixels stay square and
        // sharp, as in Preview, instead of blurring.
        .child({
            let image = el().key("image").absolute(ix, iy).size(iw * k, ih * k).pixels(&s.pixels).inert();
            let px_per_pt = s.shot.as_ref().map_or(1.0, |shot| shot.scale);
            if k / px_per_pt >= 2.0 { image.image_filter(ImageFilter::Nearest) } else { image }
        })
        .children(patches.enumerate().filter_map(|(i, p)| p.as_ref().map(|p| patch_el(p, i, m))))
        .child(canvas(shape(items.clone(), m, (dw, dh))).key("strokes").absolute(0.0, 0.0).size(dw, dh).inert())
        .children(items.enumerate().filter_map(|(i, a)| mark_el(a, i, m)));
    if let Some(a) = s.selected.and_then(|i| s.doc.items.get(i)) {
        image = image.children(selection_chrome(a, m, t));
    }
    if let Some(draft) = s.crop_draft.filter(|_| cropping) {
        image = image.children(crop_chrome(draft, m, (dw, dh), s.shot.as_ref().map_or(1.0, |shot| shot.scale), t));
    }
    if let Some(typing) = &s.typing {
        let [x, y] = m.pt(typing.a);
        image = image.child(
            text_input(&s.field, text_style(typing, k))
                .key("typing")
                .label("Annotation text")
                .absolute(x, y)
                .min_w(24.0)
                .color(rgb(typing.color))
                .caret_color(rgb(typing.color))
                .on_edit(|s: &mut Editor| &mut s.field)
                .on_submit(|s: &mut Editor, _: &mut Tx| s.commit_text()),
        );
    }

    // The shadow is its own layer under the capture, so the capture's clip can't cut it off.
    let (shadow_y, shadow_blur, shadow_alpha) = render::BACKDROP_SHADOW;
    let shadow = match backdrop {
        Some(b) if b.shadow => el().box_shadow(Shadow::core_animation(0.0, shadow_y * k, shadow_blur * k, Color::BLACK.alpha(shadow_alpha))),
        Some(_) => el(),
        // A page lifted off the stage: lighter on the light stage, where a dark shadow reads heavy.
        None => el()
            .box_shadow(Shadow::core_animation(0.0, 1.0, 3.0, Color::BLACK.alpha(if t.dark { 0.25 } else { 0.12 })))
            .box_shadow(Shadow::core_animation(0.0, 10.0, 30.0, Color::BLACK.alpha(if t.dark { 0.3 } else { 0.16 }))),
    };
    let shadow = shadow.key("shadow").absolute(pad * k, pad * k).size(dw, dh).radius(radius).fill(Color::BLACK).inert();
    let mut frame = el().key("frame").size(dw + 2.0 * pad * k, dh + 2.0 * pad * k);
    if let Some(b) = backdrop {
        let stops: Vec<(f32, Color)> = render::backdrop_stops(b.preset).into_iter().map(|(at, c)| (at, rgb(c))).collect();
        frame = frame.linear_gradient(render::BACKDROP_ANGLE, stops);
    }
    // The stage is a drawing surface: a crop or a new background lands at once, without the
    // layout springing between sizes while the marks inside jump. It fills the window, as a
    // full-size content view does, so zoomed content runs on under the toolbar; at rest the
    // capture is centred in the part below it (HIG › Layout; WWDC25 "Meet Liquid Glass": keep
    // content and glass apart when nothing is moving).
    let pan = s.clamped_pan(s.pan, k);
    el().key("stage")
        .w_full()
        .h_full()
        .center()
        .instant_changes()
        .clip_rounded(0.0)
        .on_layout(|s: &mut Editor, [_, _, w, h]| s.stage_size = (w, (h - TOOLBAR_H).max(0.0)))
        // Pinch to zoom about the fingers, ⌘-scroll to zoom about the pointer, scroll to pan.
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
        .child(frame.child(shadow).child(image.absolute(pad * k, pad * k)).offset(pan[0], pan[1] + TOOLBAR_H / 2.0))
}

/// A control that can't be used right now: dimmed, and announced as unavailable.
fn dimmed(control: El, disabled: bool) -> El {
    if disabled { control.disabled(true).opacity(0.3) } else { control }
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
    }
}

fn toggle(s: &mut Editor, pop: Pop) {
    s.commit_text();
    s.popover = if s.popover == Some(pop) { None } else { Some(pop) };
}

/// The style the toolbar's swatch shows and the Style popover edits: the selected
/// annotation's, or what the next one will get.
struct Style {
    color: Option<usize>,
    width: Option<usize>,
    can_fill: bool,
    filled: bool,
}

fn style_of(s: &Editor) -> Style {
    let selected = s.selected.and_then(|i| s.doc.items.get(i));
    Style {
        color: selected.and_then(|a| PALETTE.iter().position(|(_, c)| *c == a.color)).or(selected.is_none().then_some(s.color)),
        width: selected.and_then(|a| WIDTHS.iter().position(|w| *w == a.width)).or(selected.is_none().then_some(s.width)),
        can_fill: selected.map_or(s.tool.can_fill(), |a| a.tool.can_fill()),
        filled: selected.map_or(s.fill, |a| a.filled),
    }
}

/// The toolbar: one row, on Liquid Glass, laid out as macOS 27's unified toolbar (HIG ›
/// Toolbars): the title on the leading edge, not on glass; the tools with the style and
/// background buttons in the centre; the edit actions, then the one prominent action, on the
/// trailing edge — three glass groupings in all. Groups are 36 pt capsules 8 pt from the bar's
/// edges and 8 pt apart. While cropping, the trailing edge holds the crop's actions, and Crop is
/// the prominent one.
fn toolbar(s: &Editor, t: &Theme, leading: f32) -> El {
    let tool = |tool: Tool| {
        ui::bar_button(tool.label(), format!("{} ({})", tool.label(), tool.key().to_ascii_uppercase()), tool_icon(tool), s.tool == tool, t)
            .on_press(move |s: &mut Editor| s.set_tool(tool))
    };
    let style = style_of(s);
    // The swatch is a colour well: it shows the colour in use, the one coloured thing here.
    let ink = style.color.map_or(t.secondary, |i| rgb(PALETTE[i].1));
    let swatch = ui::bar_slot("style-button", "Colour and Stroke".into(), s.popover == Some(Pop::Style), t)
        .label("Style")
        .w_fit()
        .px(6.0)
        .gap(4.0)
        .on_press(|s: &mut Editor| toggle(s, Pop::Style))
        .child(el().size(18.0, 18.0).radius(9.0).fill(ink).border(if t.increase_contrast { 1.0 } else { 0.5 }, if t.increase_contrast { t.contrast_border } else { t.tertiary }))
        .child(icon(&icons::CHEVRON_UP_DOWN, 9.0).color(t.secondary));
    let background = ui::bar_button("Background", "Background".into(), &icons::PHOTO, s.popover == Some(Pop::Background), t)
        .key("background-button")
        .on_press(|s: &mut Editor| toggle(s, Pop::Background));
    let mut tools = ui::bar_group("tools", "Tools", t)
        .role("toolbar")
        .children(Tool::ALL[..2].iter().map(|t| tool(*t)))
        .child(ui::bar_divider(t))
        .children(Tool::ALL[2..].iter().map(|t| tool(*t)));
    // Cropping has no style to set: the room goes to the crop's own actions.
    if s.tool != Tool::Crop {
        tools = tools.child(ui::bar_divider(t)).child(swatch).child(background);
    }

    let trailing = if s.tool == Tool::Crop {
        // Text buttons get a group of their own, apart from the icon groups (HIG › Toolbars).
        let text_button = |key: &'static str, label: &'static str| {
            ui::bar_slot(key, label.into(), false, t).w_fit().px(12.0).child(text(label).font(type_::BODY).color(t.label))
        };
        row()
            .gap(metric::BAR_GAP)
            .items_center()
            .child(
                ui::bar_group("crop-actions", "Crop", t)
                    .child(text_button("crop-reset", "Reset").on_press(|s: &mut Editor| s.crop_draft = Some(s.full())))
                    .child(text_button("crop-cancel", "Cancel").on_press(|s: &mut Editor| s.set_tool(Tool::Select))),
            )
            .child(ui::bar_prominent("crop-apply", "Crop", t).help("Crop (Return)").on_press(|s: &mut Editor| s.apply_crop()))
    } else {
        let mut edit = ui::bar_group("edit", "Edit", t);
        if s.selected.is_some() {
            edit = edit.child(ui::bar_button("Delete", "Delete (⌫)".into(), &icons::TRASH, false, t).on_press(|s: &mut Editor| s.delete_selected()));
        }
        edit = edit
            .child(zoom_button(s, t))
            .child(ui::bar_divider(t))
            .child(dimmed(ui::bar_button("Undo", "Undo (⌘Z)".into(), &icons::UNDO, false, t), s.undo_stack.is_empty() && s.typing.is_none()).on_press(|s: &mut Editor| s.undo()))
            .child(dimmed(ui::bar_button("Redo", "Redo (⇧⌘Z)".into(), &icons::REDO, false, t), s.redo_stack.is_empty()).on_press(|s: &mut Editor| s.redo()))
            .child(ui::bar_button("Copy", "Copy to Clipboard (⌘C)".into(), &icons::COPY, false, t).on_press(|s: &mut Editor| copy(s)));
        row()
            .gap(metric::BAR_GAP)
            .items_center()
            .child(edit)
            .child(ui::bar_prominent("save", "Save", t).help("Save and Close (⌘S)").on_press(|s: &mut Editor, tx: &mut Tx| save(s, tx)))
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
        .child(row().grow(1.0).min_w(0.0).child(text(s.title.as_str()).key("title").font(type_::HEADLINE).color(t.label).truncate()))
        .child(tools)
        // The trailing items keep their size; when the window is narrow the title gives way.
        .child(row().grow(1.0).justify_end().child(trailing))
}

/// macOS 27's hard scroll edge under a toolbar with a free-floating title: while content runs
/// under the toolbar, what is beneath it is blurred and evened out towards the stage's colour,
/// with a hairline along the bottom, so the title and the glass groups stay legible (WWDC26
/// "Modernize your AppKit app": the automatic edge effect resolves to hard when the title is
/// free-floating; HIG › Layout: a scroll edge effect, not a solid bar). It shows only while
/// something is under the toolbar. Under Reduce Transparency the blur is skipped (Rune does
/// that) and the fill is opaque; under Increase Contrast the hairline is a contrasting line;
/// under Reduce Motion it comes and goes without a fade, since a blur shouldn't animate.
fn toolbar_pocket(t: &Theme) -> El {
    let solid = t.reduce_transparency || t.increase_contrast;
    el().key("toolbar-pocket")
        .absolute(0.0, 0.0)
        .w_full()
        .h(TOOLBAR_H)
        .backdrop_blur(BackdropBlur::new(20.0).saturate(1.4))
        .fill(if solid { t.under_page } else { t.under_page.alpha(0.78) })
        .border_sides([0.0, 0.0, if t.increase_contrast { 1.0 } else { 0.5 }, 0.0], if t.increase_contrast { t.contrast_border } else { t.separator })
        .inert()
        .transition(if t.reduce_motion { Transition::none() } else { Transition::opacity().springs(SpringPair::new(Spring::new(0.2, 0.0), Spring::new(0.2, 0.0))) })
}

/// Whether the content runs under the toolbar: zoomed or panned so that its top edge is above
/// the part of the stage below the toolbar.
fn runs_under_toolbar(s: &Editor, window: (f32, f32)) -> bool {
    if s.shot.is_none() {
        return false;
    }
    let (cw, ch) = s.content_size();
    let k = s.zoom.unwrap_or_else(|| fit_scale((cw, ch), window));
    let pan = s.clamped_pan(s.pan, k);
    (window.1 - TOOLBAR_H) / 2.0 + pan[1] - ch * k / 2.0 < -0.5
}

/// The zoom level, as a pop-up button whose menu zooms in, out, to actual size or to fit. Wide
/// enough for "1600%", so the group doesn't shift as the level changes.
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
                .item(rune::PopupItem::new("out", "Zoom Out").key_equivalent("cmd+-".parse().expect("a valid shortcut")))
                .separator()
                .item(rune::PopupItem::new("actual", "Actual Size").checked(s.zoom == Some(1.0)).key_equivalent("cmd+0".parse().expect("a valid shortcut")))
                .item(rune::PopupItem::new("fit", "Zoom to Fit").checked(fitted).key_equivalent("cmd+9".parse().expect("a valid shortcut")));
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

/// A round colour or gradient chip, 28 pt to hit, with an accent ring when chosen.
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
                .child(inner.size(16.0, 16.0).radius(8.0).border(if t.increase_contrast { 1.0 } else { 0.5 }, if t.increase_contrast { t.contrast_border } else { t.tertiary })),
        )
}

/// A popover, under the toolbar button keyed `anchor`; a click outside or Escape closes it.
///
/// macOS 27's popover: regular Liquid Glass at a 20 pt corner, its content 13 pt in, so the
/// 28 pt round chips and capsules inside sit concentric with it. The editor's window is opaque,
/// and what the glass has to show is the capture under it rather than the desktop behind the
/// window, so it is Glimp's in-window glass (`ui::glass`), not the system's. It grows out of its
/// button on a short spring (WWDC25 "Meet Liquid Glass": a popover pops open from its control),
/// and only fades under Reduce Motion.
fn popover(key: &'static str, label: &'static str, anchor: &'static str, t: &Theme) -> El {
    let appear = if t.reduce_motion {
        Transition::opacity().springs(SpringPair::new(Spring::new(0.15, 0.0), Spring::new(0.12, 0.0)))
    } else {
        Transition::scale_anchor(0.94, Vec2::new(0.5, 0.0)).springs(SpringPair::new(Spring::new(0.35, 0.15), Spring::new(0.2, 0.0)))
    };
    ui::glass_popover(col().key(key).role("dialog").label(label).gap(8.0), t)
        .anchored(anchor, Side::Bottom, Align::Center, 6.0)
        .anchored_margin(metric::BAR_GAP)
        .transition(appear)
        .modal(true, |s: &mut Editor| s.popover = None)
        .on_escape(|s: &mut Editor, _: &mut Tx| s.popover = None)
}

/// A labelled row of a popover: the label in a fixed column, then its control.
fn popover_row(label: &'static str, t: &Theme, control: El) -> El {
    row().min_h(metric::HIT).items_center().child(text(label).font(type_::BODY).color(t.secondary).w(64.0)).child(control)
}

/// Colour, stroke weight and fill.
fn style_popover(s: &Editor, t: &Theme) -> El {
    let style = style_of(s);
    let swatches = PALETTE.iter().enumerate().map(|(i, (name, c))| chip(name, style.color == Some(i), t, el().fill(rgb(*c))).on_press(move |s: &mut Editor| s.set_color(i)));
    let widths = WIDTHS.iter().enumerate().map(|(i, w)| {
        let dot = 3.0 + w * 1.2;
        let name: &'static str = ["Thin", "Medium", "Thick"][i];
        ui::bar_slot(name, name.to_string(), style.width == Some(i), t).on_press(move |s: &mut Editor| s.set_width(i)).child(el().size(dot, dot).radius(dot / 2.0).fill(t.label))
    });
    popover("style-popover", "Style", "style-button", t)
        .child(popover_row("Colour", t, row().key("colors").role("radiogroup").label("Colour").children(swatches)))
        .child(popover_row("Weight", t, row().key("widths").role("radiogroup").label("Stroke Weight").children(widths)))
        .child(popover_row("Fill", t, dimmed(ui::switch("Fill", "Fill Shape", style.filled && style.can_fill, t), !style.can_fill).on_press(|s: &mut Editor| s.toggle_fill())))
}

/// The Background popover: a standard popover's layout of labelled rows.
fn backdrop_popover(s: &Editor, t: &Theme) -> El {
    let backdrop = s.doc.backdrop;
    let presets = BACKDROPS.iter().enumerate().map(|(i, (name, _, _))| {
        let stops: Vec<(f32, Color)> = render::backdrop_stops(i).into_iter().map(|(at, c)| (at, rgb(c))).collect();
        chip(name, backdrop.is_some_and(|b| b.preset == i), t, el().linear_gradient(render::BACKDROP_ANGLE, stops))
            .on_press(move |s: &mut Editor| s.set_backdrop(|b| Some(Backdrop { preset: i, ..b.unwrap_or_default() })))
    });
    let none = chip("None", backdrop.is_none(), t, el().fill(t.control_background).center().child(icon(&icons::CLOSE, 9.0).color(t.secondary)))
        .on_press(|s: &mut Editor| s.set_backdrop(|_| None));
    let mut panel = popover("background-popover", "Background", "background-button", t)
        .child(popover_row("Style", t, row().key("backdrops").role("radiogroup").label("Background").child(none).children(presets)));
    if let Some(b) = backdrop {
        let paddings = PADDINGS.iter().enumerate().map(|(i, pad)| {
            let name: &'static str = ["Small Padding", "Medium Padding", "Large Padding"][i];
            let inset = 9.0 - i as f32 * 2.5;
            ui::bar_slot(name, name.to_string(), b.padding == *pad, t)
                .on_press(move |s: &mut Editor| s.set_backdrop(|b| b.map(|b| Backdrop { padding: PADDINGS[i], ..b })))
                .child(el().size(18.0, 14.0).radius(3.0).border(1.0, t.secondary).center().child(el().size(18.0 - inset, 14.0 - inset).radius(1.5).fill(t.label)))
        });
        panel = panel
            .child(el().w_full().h(0.5).fill(t.separator))
            .child(popover_row("Padding", t, row().key("paddings").role("radiogroup").label("Padding").children(paddings)))
            .child(popover_row(
                "Shadow",
                t,
                ui::switch("Shadow", "Shadow", b.shadow, t).on_press(|s: &mut Editor| s.set_backdrop(|b| b.map(|b| Backdrop { shadow: !b.shadow, ..b }))),
            ));
    }
    panel
}

pub fn view(s: &Editor, cx: &mut Cx<Editor>) -> El {
    let t = Theme::of(cx);
    // Clear the traffic lights.
    let leading = cx.chrome_insets().leading.max(78.0) + 8.0;
    let window = cx.window_size();
    // One surface, `underPageBackgroundColor` as behind a document, from the window's top edge
    // down: the title bar is transparent, the stage runs under it, and the toolbar's groups
    // float over both in Liquid Glass. The canvas is the content layer and has no glass on it.
    let mut root = el().key("editor").w_full().h_full().fill(t.under_page).child(stage(s, &t, window));
    if runs_under_toolbar(s, window) {
        root = root.child(toolbar_pocket(&t));
    }
    root = root.child(toolbar(s, &t, leading));
    match s.popover {
        _ if s.tool == Tool::Crop => {}
        Some(Pop::Style) => root = root.child(style_popover(s, &t)),
        Some(Pop::Background) => root = root.child(backdrop_popover(s, &t)),
        None => {}
    }
    root
}

/// The demo session exported to an image: the export path, end to end, without a screen.
pub fn render_demo() -> Result<Shot, String> {
    let mut e = init();
    demo(&mut e);
    let (shot, doc) = e.snapshot().ok_or("no capture")?;
    export(&shot, &doc)
}

/// The demo with a background, for checking that the editor and the export agree on it.
pub fn render_demo_backdrop() -> Result<Shot, String> {
    let mut e = init();
    demo_backdrop(&mut e);
    let (shot, doc) = e.snapshot().ok_or("no capture")?;
    export(&shot, &doc)
}

/// A sample session for snapshots: a gradient "capture" with one of each annotation.
pub fn demo(s: &mut Editor) {
    let (w, h) = (1280u32, 800u32);
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let stripe = if (x / 8) % 2 == 0 { 18 } else { 0 };
            px.extend_from_slice(&[(40 + x * 60 / w) as u8 + stripe, (70 + y * 80 / h) as u8, (150 + x * 70 / w) as u8, 255]);
        }
    }
    s.load(Shot::new(w, h, px, 2.0));
    let mut add = |tool: Tool, a: [f32; 2], b: [f32; 2], color: usize, filled: bool| {
        let mut ann = Annotation::new(tool, a, PALETTE[color].1, WIDTHS[1]);
        ann.b = b;
        ann.filled = filled;
        match tool {
            Tool::Text => ann.text = "Ship this".into(),
            Tool::Counter => ann.number = s.next_number(),
            Tool::Pen => ann.points = (0..40).map(|i| [a[0] + i as f32 * 3.0, a[1] + (i as f32 * 0.5).sin() * 12.0]).collect(),
            _ => {}
        }
        s.place(ann);
    };
    add(Tool::Pixelate, [380.0, 60.0], [560.0, 140.0], 0, false);
    add(Tool::Blur, [60.0, 190.0], [200.0, 250.0], 0, false);
    add(Tool::Arrow, [80.0, 320.0], [240.0, 270.0], 0, false);
    add(Tool::Rect, [60.0, 50.0], [280.0, 160.0], 4, false);
    add(Tool::Rect, [230.0, 190.0], [290.0, 240.0], 5, true);
    add(Tool::Ellipse, [330.0, 190.0], [520.0, 320.0], 3, false);
    add(Tool::Highlight, [60.0, 340.0], [300.0, 370.0], 2, false);
    add(Tool::Line, [340.0, 350.0], [560.0, 350.0], 7, false);
    add(Tool::Pen, [420.0, 250.0], [0.0, 0.0], 1, false);
    add(Tool::Text, [300.0, 30.0], [0.0, 0.0], 7, false);
    add(Tool::Counter, [60.0, 50.0], [0.0, 0.0], 0, false);
    add(Tool::Counter, [330.0, 200.0], [0.0, 0.0], 0, false);
    s.undo_stack.clear();
}

/// The demo with the ellipse selected.
pub fn demo_select(s: &mut Editor) {
    demo(s);
    s.set_tool(Tool::Select);
    s.selected = s.doc.items.iter().position(|a| a.tool == Tool::Ellipse);
}

/// The demo with the Style popover open.
pub fn demo_style(s: &mut Editor) {
    demo(s);
    s.popover = Some(Pop::Style);
}

/// The demo part-way through a crop.
pub fn demo_crop(s: &mut Editor) {
    demo(s);
    s.set_tool(Tool::Crop);
    s.crop_draft = Some([40.0, 20.0, 400.0, 260.0]);
}

/// The demo cropped, spotlit and set on a background.
pub fn demo_backdrop(s: &mut Editor) {
    demo(s);
    let mut spot = Annotation::new(Tool::Spotlight, [40.0, 30.0], PALETTE[0].1, WIDTHS[1]);
    spot.b = [300.0, 180.0];
    s.place(spot);
    s.doc.crop = Some([20.0, 10.0, 580.0, 370.0]);
    s.doc.backdrop = Some(Backdrop { preset: 2, ..Backdrop::default() });
    s.undo_stack.clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loaded() -> Editor {
        let mut e = init();
        e.load(Shot::new(400, 300, vec![255; 400 * 300 * 4], 1.0));
        e
    }

    fn line(e: &mut Editor, a: [f32; 2], b: [f32; 2]) {
        let mut ann = Annotation::new(Tool::Line, a, [0, 0, 0], 4.0);
        ann.b = b;
        e.place(ann);
    }

    /// A 400 × 300 pt capture in a default-size window: shown 1:1, centred on the stage.
    fn runtime(e: Editor) -> rune::Runtime<Editor> {
        let mut rt = rune::Runtime::new(e, view, DEFAULT_SIZE, rune::Env { system_dark: true, scale: 2.0 });
        rt.frame(0.0);
        rt
    }

    /// The window point over image point `p`, for a capture shown 1:1.
    fn at(rt: &rune::Runtime<Editor>, p: [f32; 2]) -> (f32, f32) {
        let (cx, cy) = rt.find("canvas").expect("the capture is on the stage");
        let [_, _, vw, vh] = rt.state.view_rect();
        let [ox, oy, _, _] = rt.state.view_rect();
        (cx - vw / 2.0 + p[0] - ox, cy - vh / 2.0 + p[1] - oy)
    }

    fn drag(rt: &mut rune::Runtime<Editor>, from: [f32; 2], to: [f32; 2]) {
        let (a, b) = (at(rt, from), at(rt, to));
        rt.pointer_down(a.0, a.1);
        rt.pointer_move((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
        rt.pointer_move(b.0, b.1);
        rt.pointer_up(b.0, b.1);
        rt.frame(0.0);
    }

    fn click(rt: &mut rune::Runtime<Editor>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is on screen"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
    }

    #[test]
    fn dragging_on_the_capture_draws_with_the_selected_tool() {
        let mut rt = runtime(loaded());
        drag(&mut rt, [150.0, 130.0], [250.0, 170.0]);
        assert_eq!(rt.state.doc.items.len(), 1);
        let arrow = &rt.state.doc.items[0];
        assert_eq!(arrow.tool, Tool::Arrow);
        assert!(annot::dist(arrow.a, [150.0, 130.0]) < 1.0, "{:?}", arrow.a);
        assert!(annot::dist(arrow.b, [250.0, 170.0]) < 1.0, "{:?}", arrow.b);
        assert_eq!(arrow.color, PALETTE[0].1);
    }

    #[test]
    fn the_bars_pick_tool_colour_weight_and_fill() {
        let mut rt = runtime(loaded());
        for key in ["Rectangle", "style-button", "Blue", "Thick", "Fill"] {
            click(&mut rt, key);
        }
        assert_eq!(rt.state.tool, Tool::Rect);
        assert_eq!(rt.state.popover, Some(Pop::Style), "picking a colour leaves the popover open");
        drag(&mut rt, [160.0, 120.0], [240.0, 180.0]);
        assert_eq!((rt.state.popover, rt.state.doc.items.len()), (None, 0), "a press outside only closes it");
        drag(&mut rt, [160.0, 120.0], [240.0, 180.0]);
        let rect = &rt.state.doc.items[0];
        assert_eq!((rect.tool, rect.color, rect.width, rect.filled), (Tool::Rect, PALETTE[4].1, 7.0, true));
    }

    #[test]
    fn a_stray_click_draws_nothing_and_undo_is_a_toolbar_button() {
        let mut rt = runtime(loaded());
        let (x, y) = at(&rt, [200.0, 150.0]);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        assert!(rt.state.doc.items.is_empty(), "a click with the arrow tool is not an arrow");
        drag(&mut rt, [150.0, 150.0], [250.0, 150.0]);
        assert_eq!(rt.state.doc.items.len(), 1);
        click(&mut rt, "Undo");
        assert!(rt.state.doc.items.is_empty());
        click(&mut rt, "Redo");
        assert_eq!(rt.state.doc.items.len(), 1);
    }

    #[test]
    fn a_click_with_the_counter_tool_places_numbered_badges() {
        let mut e = loaded();
        e.set_tool(Tool::Counter);
        let mut rt = runtime(e);
        for x in [140.0, 200.0, 260.0] {
            let (wx, wy) = at(&rt, [x, 150.0]);
            rt.pointer_down(wx, wy);
            rt.pointer_up(wx, wy);
            rt.frame(0.0);
        }
        assert_eq!(rt.state.doc.items.iter().map(|a| a.number).collect::<Vec<_>>(), [1, 2, 3]);
    }

    #[test]
    fn select_picks_moves_and_deletes() {
        let mut e = loaded();
        line(&mut e, [100.0, 100.0], [200.0, 100.0]);
        line(&mut e, [100.0, 200.0], [200.0, 200.0]);
        e.set_tool(Tool::Select);
        let mut rt = runtime(e);
        // Drag the first line down by 30.
        drag(&mut rt, [150.0, 100.0], [150.0, 130.0]);
        assert_eq!(rt.state.selected, Some(0));
        assert!(annot::dist(rt.state.doc.items[0].a, [100.0, 130.0]) < 1.0, "{:?}", rt.state.doc.items[0].a);
        assert_eq!(rt.state.doc.items[1].a, [100.0, 200.0], "the other line stayed");
        assert!(rt.find("selection").is_some() && rt.find("handle-1").is_some(), "the selection shows its outline and handles");
        click(&mut rt, "Delete");
        assert_eq!(rt.state.doc.items.len(), 1);
        assert_eq!(rt.state.selected, None);
        // One undo brings the line back where it was moved to; another puts it where it began.
        rt.state.undo();
        assert_eq!(rt.state.doc.items.len(), 2);
        rt.state.undo();
        assert_eq!(rt.state.doc.items[0].a, [100.0, 100.0]);
    }

    #[test]
    fn a_click_that_only_selects_leaves_no_undo_step_and_empty_space_deselects() {
        let mut e = loaded();
        line(&mut e, [100.0, 100.0], [200.0, 100.0]);
        e.set_tool(Tool::Select);
        let steps = e.undo_stack.len();
        let mut rt = runtime(e);
        let (x, y) = at(&rt, [150.0, 100.0]);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        assert_eq!(rt.state.selected, Some(0));
        assert_eq!(rt.state.undo_stack.len(), steps);
        let (x, y) = at(&rt, [300.0, 250.0]);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        assert_eq!(rt.state.selected, None);
    }

    #[test]
    fn dragging_a_handle_resizes() {
        let mut e = loaded();
        line(&mut e, [100.0, 100.0], [200.0, 100.0]);
        e.set_tool(Tool::Select);
        e.selected = Some(0);
        let mut rt = runtime(e);
        drag(&mut rt, [200.0, 100.0], [260.0, 160.0]);
        let l = &rt.state.doc.items[0];
        assert_eq!(l.a, [100.0, 100.0], "the other end is pinned");
        assert!(annot::dist(l.b, [260.0, 160.0]) < 1.0, "{:?}", l.b);
    }

    fn press(rt: &mut rune::Runtime<Editor>, p: [f32; 2]) {
        let (x, y) = at(rt, p);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
    }

    #[test]
    fn what_was_just_drawn_is_adjusted_without_changing_tool() {
        let mut rt = runtime(loaded());
        drag(&mut rt, [100.0, 100.0], [200.0, 100.0]);
        assert_eq!((rt.state.tool, rt.state.selected), (Tool::Arrow, Some(0)), "the new arrow keeps its handles");
        assert!(rt.find("handle-1").is_some());
        // Its head is dragged somewhere else, then the whole arrow down by 40.
        drag(&mut rt, [200.0, 100.0], [260.0, 160.0]);
        drag(&mut rt, [180.0, 130.0], [180.0, 170.0]);
        assert_eq!(rt.state.doc.items.len(), 1, "neither drag drew a second arrow");
        let arrow = &rt.state.doc.items[0];
        assert!(annot::dist(arrow.a, [100.0, 140.0]) < 1.0 && annot::dist(arrow.b, [260.0, 200.0]) < 1.0, "{arrow:?}");
        // A drag anywhere else draws the next one, which takes the selection.
        drag(&mut rt, [300.0, 50.0], [350.0, 80.0]);
        assert_eq!((rt.state.doc.items.len(), rt.state.selected), (2, Some(1)));
        // Each change is its own undo step.
        for _ in 0..3 {
            rt.state.undo();
        }
        assert_eq!(rt.state.doc.items[0].b, [200.0, 100.0]);
    }

    #[test]
    fn a_click_with_a_drawing_tool_selects_what_is_under_it() {
        let mut e = loaded();
        line(&mut e, [100.0, 100.0], [200.0, 100.0]);
        let steps = e.undo_stack.len();
        let mut rt = runtime(e);
        press(&mut rt, [150.0, 100.0]);
        assert_eq!((rt.state.tool, rt.state.selected, rt.state.doc.items.len()), (Tool::Arrow, Some(0), 1));
        click(&mut rt, "style-button");
        click(&mut rt, "Green");
        assert_eq!(rt.state.doc.items[0].color, PALETTE[3].1, "and the style applies to it");
        rt.state.popover = None;
        rt.invalidate();
        rt.frame(0.0);
        press(&mut rt, [300.0, 250.0]);
        assert_eq!(rt.state.selected, None, "a click on nothing lets go");
        assert_eq!(rt.state.undo_stack.len(), steps + 1, "only the colour is an undo step");
    }

    #[test]
    fn areas_are_drawn_over_each_other_but_still_resize_by_their_handles() {
        let mut e = loaded();
        e.set_tool(Tool::Blur);
        let mut rt = runtime(e);
        drag(&mut rt, [100.0, 100.0], [200.0, 180.0]);
        assert_eq!(rt.state.selected, Some(0));
        drag(&mut rt, [150.0, 140.0], [260.0, 220.0]);
        assert_eq!(rt.state.doc.items.len(), 2, "a drag inside the last blur draws another");
        assert_eq!(rt.state.doc.items[0].rect(), [100.0, 100.0, 100.0, 80.0]);
        drag(&mut rt, [260.0, 220.0], [300.0, 250.0]);
        assert_eq!(rt.state.doc.items.len(), 2);
        assert_eq!(rt.state.doc.items[1].rect(), [150.0, 140.0, 150.0, 110.0], "its corner handle resized it");
    }

    #[test]
    fn pen_strokes_and_counters_do_not_take_the_selection() {
        let mut e = loaded();
        e.set_tool(Tool::Pen);
        let mut rt = runtime(e);
        drag(&mut rt, [100.0, 100.0], [200.0, 100.0]);
        drag(&mut rt, [150.0, 100.0], [150.0, 160.0]);
        assert_eq!((rt.state.doc.items.len(), rt.state.selected), (2, None), "strokes can cross");
    }

    #[test]
    fn text_is_reopened_recoloured_and_reworded() {
        let mut e = loaded();
        e.set_tool(Tool::Text);
        let mut rt = runtime(e);
        press(&mut rt, [100.0, 100.0]);
        assert!(rt.state.typing.is_some());
        rt.state.field = TextEdit::new("Look here");
        rt.state.commit_text();
        rt.frame(0.0);
        assert_eq!(rt.state.selected, Some(0), "finished text is selected");
        click(&mut rt, "style-button");
        click(&mut rt, "Blue");
        click(&mut rt, "Thick");
        assert_eq!((rt.state.doc.items[0].color, rt.state.doc.items[0].width), (PALETTE[4].1, 7.0));
        rt.state.popover = None;
        rt.invalidate();
        rt.frame(0.0);
        // A click on it with the Text tool puts it back in the field, as it was styled.
        press(&mut rt, [110.0, 110.0]);
        assert!(rt.state.doc.items.is_empty());
        assert_eq!(rt.state.field.text, "Look here");
        assert_eq!(rt.state.typing.as_ref().map(|a| (a.a, a.color)), Some(([100.0, 100.0], PALETTE[4].1)));
        rt.state.field = TextEdit::new("Look there");
        rt.state.commit_text();
        assert_eq!(rt.state.doc.items[0].text, "Look there");
        // One undo returns the old wording; a click elsewhere starts a new text instead.
        rt.state.undo();
        assert_eq!(rt.state.doc.items[0].text, "Look here");
        rt.invalidate();
        rt.frame(0.0);
        press(&mut rt, [300.0, 250.0]);
        assert_eq!(rt.state.doc.items.len(), 1);
        assert_eq!(rt.state.typing.as_ref().map(|a| a.a), Some([300.0, 250.0]));
    }

    #[test]
    fn restyling_applies_to_the_selection_and_is_undoable() {
        let mut e = loaded();
        line(&mut e, [100.0, 100.0], [200.0, 100.0]);
        e.set_tool(Tool::Select);
        e.selected = Some(0);
        let mut rt = runtime(e);
        click(&mut rt, "style-button");
        click(&mut rt, "Green");
        click(&mut rt, "Thin");
        assert_eq!((rt.state.doc.items[0].color, rt.state.doc.items[0].width), (PALETTE[3].1, 2.0));
        rt.state.undo();
        rt.state.undo();
        assert_eq!((rt.state.doc.items[0].color, rt.state.doc.items[0].width), ([0, 0, 0], 4.0));
    }

    #[test]
    fn keys_nudge_duplicate_and_delete_the_selection() {
        let mut e = loaded();
        line(&mut e, [100.0, 100.0], [200.0, 100.0]);
        e.set_tool(Tool::Select);
        e.selected = Some(0);
        e.nudge([10.0, 0.0]);
        assert_eq!(e.doc.items[0].a, [110.0, 100.0]);
        e.duplicate_selected();
        assert_eq!(e.doc.items.len(), 2);
        assert_eq!(e.selected, Some(1), "the copy is selected");
        assert_eq!(e.doc.items[1].a, [122.0, 112.0], "and offset so it can be seen");
        e.delete_selected();
        assert_eq!(e.doc.items.len(), 1);
    }

    #[test]
    fn crop_is_dragged_applied_and_undone() {
        let mut e = loaded();
        line(&mut e, [100.0, 100.0], [200.0, 100.0]);
        e.set_tool(Tool::Crop);
        assert_eq!(e.crop_draft, Some([0.0, 0.0, 400.0, 300.0]), "cropping starts from the whole image");
        let mut rt = runtime(e);
        drag(&mut rt, [50.0, 40.0], [250.0, 190.0]);
        let draft = rt.state.crop_draft.unwrap();
        assert!(annot::dist([draft[0], draft[1]], [50.0, 40.0]) < 1.0 && (draft[2] - 200.0).abs() < 1.0 && (draft[3] - 150.0).abs() < 1.0, "{draft:?}");
        assert!(rt.find("crop").is_some(), "the crop rectangle is drawn");
        assert_eq!(rt.state.doc.crop, None, "nothing is cropped until it is applied");
        click(&mut rt, "crop-apply");
        assert_eq!(rt.state.doc.crop, Some(draft));
        assert_eq!(rt.state.tool, Tool::Select);
        assert_eq!(rt.state.view_rect(), draft, "the stage now shows the crop");
        assert_eq!(rt.state.doc.items[0].a, [100.0, 100.0], "annotations keep their image coordinates");
        // Drawing on the cropped view lands in image coordinates.
        rt.state.set_tool(Tool::Line);
        rt.frame(0.0);
        drag(&mut rt, [60.0, 50.0], [120.0, 50.0]);
        assert!(annot::dist(rt.state.doc.items[1].a, [60.0, 50.0]) < 1.0, "{:?}", rt.state.doc.items[1].a);
        rt.state.undo();
        rt.state.undo();
        assert_eq!(rt.state.doc.crop, None);
    }

    #[test]
    fn a_crop_edge_is_dragged_by_itself() {
        let mut e = loaded();
        e.set_tool(Tool::Crop);
        let mut rt = runtime(e);
        // Straight from the whole image: the right edge in, then the top edge down.
        drag(&mut rt, [398.0, 150.0], [300.0, 180.0]);
        let d = rt.state.crop_draft.unwrap();
        assert!(d[0] == 0.0 && d[1] == 0.0 && (d[2] - 300.0).abs() < 1.0 && d[3] == 300.0, "only the right edge moved: {d:?}");
        drag(&mut rt, [150.0, 2.0], [170.0, 60.0]);
        let d = rt.state.crop_draft.unwrap();
        assert!(d[0] == 0.0 && (d[1] - 60.0).abs() < 1.0 && (d[2] - 300.0).abs() < 1.0 && (d[3] - 240.0).abs() < 1.0, "then only the top: {d:?}");
        // An edge stops short of the one opposite, and at the image's own.
        drag(&mut rt, [0.0, 150.0], [390.0, 150.0]);
        let d = rt.state.crop_draft.unwrap();
        assert!((d[2] - MIN_CROP).abs() < 1.0 && (d[0] + d[2] - 300.0).abs() < 1.0, "{d:?}");
        drag(&mut rt, [d[0], 150.0], [-50.0, 150.0]);
        assert!(rt.state.crop_draft.unwrap()[0] == 0.0);
        assert!(rt.find("crop-edge-0").is_some() && rt.find("crop-edge-3").is_some(), "each edge has its handle");
        // Corners still move two edges, and the middle still moves the crop.
        assert_eq!(crop_edge_at([100.0, 100.0, 200.0, 100.0], [200.0, 150.0], 8.0), None);
        assert_eq!(crop_edge_at([100.0, 100.0, 200.0, 100.0], [296.0, 150.0], 8.0), Some(1));
        assert_eq!(crop_edge_at([100.0, 100.0, 200.0, 100.0], [200.0, 204.0], 8.0), Some(3));
    }

    #[test]
    fn a_tiny_crop_is_ignored_and_escape_cancels() {
        let mut e = loaded();
        e.set_tool(Tool::Crop);
        let mut rt = runtime(e);
        drag(&mut rt, [50.0, 50.0], [53.0, 52.0]);
        assert_eq!(rt.state.crop_draft, Some([0.0, 0.0, 400.0, 300.0]));
        drag(&mut rt, [50.0, 40.0], [250.0, 190.0]);
        click(&mut rt, "crop-cancel");
        assert_eq!((rt.state.doc.crop, rt.state.tool), (None, Tool::Select));
    }

    #[test]
    fn the_background_is_chosen_from_its_popover() {
        let mut rt = runtime(loaded());
        assert!(rt.find("Grape").is_none(), "the presets wait in the popover");
        click(&mut rt, "background-button");
        assert_eq!(rt.state.popover, Some(Pop::Background));
        click(&mut rt, "Grape");
        let b = rt.state.doc.backdrop.expect("a background is on");
        assert_eq!((BACKDROPS[b.preset].0, b.shadow), ("Grape", true));
        click(&mut rt, "Large Padding");
        click(&mut rt, "Shadow");
        let b = rt.state.doc.backdrop.unwrap();
        assert_eq!((b.padding, b.shadow), (PADDINGS[2], false));
        click(&mut rt, "None");
        assert_eq!(rt.state.doc.backdrop, None);
        assert!(rt.find("Shadow").is_none(), "its options go with it");
        rt.state.undo();
        assert!(rt.state.doc.backdrop.is_some(), "and it is undoable");
        rt.frame(0.0);
        assert_eq!(rt.state.popover, Some(Pop::Background));
        rt.pointer_down(10.0, DEFAULT_SIZE.1 - 10.0);
        rt.pointer_up(10.0, DEFAULT_SIZE.1 - 10.0);
        rt.frame(0.0);
        assert_eq!(rt.state.popover, None, "a click outside closes the popover");
    }

    #[test]
    fn the_export_reflects_crop_and_background() {
        let mut e = loaded();
        e.doc.crop = Some([0.0, 0.0, 200.0, 100.0]);
        e.doc.backdrop = Some(Backdrop { padding: 24.0, ..Backdrop::default() });
        let (shot, doc) = e.snapshot().unwrap();
        let out = export(&shot, &doc).unwrap();
        assert_eq!((out.width, out.height), (248, 148));
    }

    #[test]
    fn undo_and_redo_walk_the_document() {
        let mut e = loaded();
        for i in 0..3 {
            line(&mut e, [0.0, 0.0], [10.0 * (i + 1) as f32, 0.0]);
        }
        e.undo();
        e.undo();
        assert_eq!(e.doc.items.len(), 1);
        e.redo();
        assert_eq!(e.doc.items.len(), 2);
        assert_eq!(e.doc.items[1].b, [20.0, 0.0], "redo restores in order");
        e.place(Annotation::new(Tool::Counter, [5.0, 5.0], [0, 0, 0], 2.0));
        assert!(e.redo_stack.is_empty(), "a new mark clears redo");
    }

    #[test]
    fn typed_text_becomes_an_annotation_unless_empty() {
        let mut e = loaded();
        e.typing = Some(Annotation::new(Tool::Text, [10.0, 10.0], [255, 0, 0], 4.0));
        e.field = TextEdit::new("Look here  ");
        e.commit_text();
        assert_eq!(e.doc.items.len(), 1);
        assert_eq!(e.doc.items[0].text, "Look here");
        e.typing = Some(Annotation::new(Tool::Text, [10.0, 10.0], [255, 0, 0], 4.0));
        e.field = TextEdit::new("   ");
        e.commit_text();
        assert_eq!(e.doc.items.len(), 1, "blank text is dropped");
        assert!(e.typing.is_none());
    }

    #[test]
    fn redaction_previews_follow_the_document() {
        let mut e = loaded();
        let mut blur = Annotation::new(Tool::Blur, [10.0, 10.0], [0, 0, 0], 2.0);
        blur.b = [110.0, 80.0];
        e.place(blur);
        line(&mut e, [0.0, 0.0], [50.0, 50.0]);
        assert!(e.patches[0].is_some() && e.patches[1].is_none());
        e.undo();
        e.undo();
        assert!(e.patches.is_empty());
        e.redo();
        assert_eq!(e.patches.len(), 1);
        assert_eq!(e.patches[0].as_ref().map(|p| p.place), Some([10.0, 10.0, 100.0, 70.0]));
    }

    #[test]
    fn load_starts_a_fresh_session_but_keeps_the_tool_settings() {
        let mut e = loaded();
        e.set_tool(Tool::Rect);
        e.color = 3;
        e.place(Annotation::new(Tool::Counter, [5.0, 5.0], [0, 0, 0], 2.0));
        e.load(Shot::new(10, 10, vec![0; 400], 1.0));
        assert!(e.doc.items.is_empty() && e.undo_stack.is_empty());
        assert_eq!((e.tool, e.color), (Tool::Rect, 3));
        assert_eq!(e.shot.as_ref().map(|s| s.width), Some(10));
    }

    #[test]
    fn zooming_keeps_the_point_under_the_pointer_still() {
        let mut e = loaded();
        e.stage_size = (1000.0, 600.0);
        // The image point at stage (560, 330), inside the capture, before zooming…
        let before = e.scale();
        let at = [560.0, 330.0];
        let u = [(at[0] - 500.0 - e.pan[0]) / before, (at[1] - 300.0 - e.pan[1]) / before];
        e.zoom_to(3.0, Some(at));
        // …is still under the pointer after.
        let after = [500.0 + e.pan[0] + u[0] * 3.0, 300.0 + e.pan[1] + u[1] * 3.0];
        assert!((after[0] - at[0]).abs() < 0.01 && (after[1] - at[1]).abs() < 0.01, "{after:?}");
        // At the capture's very edge, holding it under the pointer would push the capture off
        // the stage, so the pan stops at the edge instead.
        e.zoom_to_fit();
        e.zoom_to(3.0, Some([700.0, 400.0]));
        assert_eq!(e.pan[0], -((1200.0 - 1000.0) / 2.0 + STAGE_PAD));
    }

    #[test]
    fn zoom_steps_fit_and_actual_size() {
        let mut e = loaded();
        e.stage_size = (1000.0, 600.0);
        let fit = e.scale();
        e.zoom_in();
        assert!((e.scale() - fit * ZOOM_STEP).abs() < 1e-4);
        e.zoom_out();
        e.zoom_out();
        assert!((e.scale() - fit / ZOOM_STEP).abs() < 1e-4);
        e.actual_size();
        assert_eq!(e.scale(), 1.0);
        e.zoom_to(1000.0, None);
        assert_eq!(e.scale(), MAX_ZOOM, "clamped");
        e.zoom_to_fit();
        assert_eq!((e.zoom, e.pan), (None, [0.0, 0.0]));
    }

    #[test]
    fn panning_stops_at_the_content_edges() {
        let mut e = loaded();
        e.stage_size = (1000.0, 600.0);
        assert!(!e.pan_by([50.0, 0.0]), "a fitted capture doesn't pan");
        e.zoom_to(4.0, None);
        e.pan_by([1e6, -1e6]);
        // 400 pt wide at 4× is 1600: it can move until its edge meets the stage's, plus the margin.
        let room = (1600.0 - 1000.0) / 2.0 + STAGE_PAD;
        assert_eq!(e.pan[0], room);
        assert_eq!(e.pan[1], -((300.0 * 4.0 - 600.0) / 2.0 + STAGE_PAD));
    }

    #[test]
    fn drawing_while_zoomed_lands_in_image_coordinates() {
        let mut e = loaded();
        e.zoom = Some(2.0);
        let mut rt = runtime(e);
        rt.frame(0.0);
        let (cx, cy) = rt.find("canvas").unwrap();
        // The canvas centre is the image's centre, (200, 150); 20 stage points is 10 image points.
        rt.pointer_down(cx - 40.0, cy);
        rt.pointer_move(cx, cy);
        rt.pointer_move(cx + 40.0, cy);
        rt.pointer_up(cx + 40.0, cy);
        rt.frame(0.0);
        let a = &rt.state.doc.items[0];
        assert!(annot::dist(a.a, [180.0, 150.0]) < 1.0 && annot::dist(a.b, [220.0, 150.0]) < 1.0, "{:?} {:?}", a.a, a.b);
    }

    #[test]
    fn the_toolbar_gets_its_scroll_edge_only_while_content_runs_under_it() {
        let mut rt = runtime(loaded());
        let (_, cy) = rt.find("canvas").unwrap();
        assert!((cy - (TOOLBAR_H + (DEFAULT_SIZE.1 - TOOLBAR_H) / 2.0)).abs() < 1.0, "at rest the capture is centred below the toolbar: {cy}");
        assert!(rt.find("toolbar-pocket").is_none(), "nothing is under the toolbar");
        rt.state.zoom = Some(4.0);
        rt.invalidate();
        rt.frame(0.0);
        assert!(rt.find("toolbar-pocket").is_some(), "zoomed in, the capture runs under the toolbar");
        rt.state.zoom_to_fit();
        rt.invalidate();
        for _ in 0..20 {
            rt.frame(0.05);
        }
        assert!(rt.find("toolbar-pocket").is_none(), "back to fit, it fades away");
    }

    #[test]
    fn the_capture_fits_the_stage_and_never_scales_up() {
        assert_eq!(fit_scale((400.0, 300.0), DEFAULT_SIZE), 1.0);
        let k = fit_scale((2000.0, 1000.0), DEFAULT_SIZE);
        assert!((k - (DEFAULT_SIZE.0 - 2.0 * STAGE_PAD) / 2000.0).abs() < 1e-5, "limited by width: {k}");
    }

    #[test]
    fn the_window_is_sized_to_the_capture_within_bounds() {
        assert_eq!(window_size_for((100.0, 80.0)), MIN_SIZE);
        assert_eq!(window_size_for((5000.0, 4000.0)), (1440.0, 900.0));
    }
}
