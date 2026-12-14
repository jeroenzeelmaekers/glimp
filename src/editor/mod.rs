//! The annotation editor: a capture on a stage under a toolbar and an options bar. Draw arrows,
//! shapes, highlights, text, numbered badges, redactions and a spotlight; select, move, resize
//! and delete them; crop; add a background; then copy or save at the capture's full resolution.

pub mod annot;
mod demo;
mod gestures;
pub mod render;
mod stage;
mod typeset;
mod toolbar;
#[cfg(test)]
mod tests;

pub use demo::{demo, demo_backdrop, demo_crop, demo_select, demo_style, render_demo, render_demo_backdrop};

use rune::{Cx, El, Key, KeyEvent, Pixels, TextEdit, Tx, el};

use crate::capture::shot::Shot;
use crate::ui::theme::Theme;
use crate::{hub, platform};

use annot::{Annotation, Grab, PALETTE, Tool, WIDTHS};
use render::Backdrop;
use stage::stage;
use toolbar::{backdrop_popover, runs_under_toolbar, style_popover, toolbar, toolbar_pocket};

/// The unified toolbar's height on macOS 27: its 36 pt glass groups sit 8 pt from its edges.
/// The stage runs under it; the capture rests below it and scrolls under it when zoomed.
pub const TOOLBAR_H: f32 = 52.0;
/// Wide enough for the toolbar; short enough that a small capture isn't lost in it.
pub const MIN_SIZE: (f32, f32) = (900.0, 420.0);
pub const DEFAULT_SIZE: (f32, f32) = (1040.0, 760.0);
/// Room between the capture and the window's edges.
const STAGE_PAD: f32 = 24.0;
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
            hub::toast_done("Copied to clipboard".into());
        }
        Err(err) => hub::toast_error(format!("Couldn't copy: {err}")),
    });
}

/// Exports and writes to `path`, in the format its extension names.
fn save_to(shot: Shot, doc: Doc, path: std::path::PathBuf) {
    let format = crate::capture::shot::Format::from_id(&path.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default());
    std::thread::spawn(move || match export(&shot, &doc).and_then(|flat| flat.save(&path, format)) {
        Ok(()) => hub::toast_done(format!("Saved to {}", path.parent().map_or_else(String::new, folder_name))),
        Err(err) => hub::toast_error(format!("Couldn't save: {err}")),
    });
}

pub fn save(s: &mut Editor, tx: &mut Tx) {
    let Some((shot, doc)) = s.snapshot() else { return };
    let prefs = hub::prefs();
    save_to(shot, doc, crate::capture::file::default_path(&prefs.save_dir, &prefs.file_prefix, prefs.format));
    tx.close_window();
}

pub fn save_as(s: &mut Editor, tx: &mut Tx) {
    s.commit_text();
    let prefs = hub::prefs();
    let options = rune::FileDialogOptions {
        title: "Save Screenshot".into(),
        directory: Some(prefs.save_dir.clone()),
        file_name: Some(crate::capture::file::file_name(&prefs.file_prefix, &platform::timestamp(), prefs.format)),
        // The chosen format first; the extension picked decides the format written.
        filters: std::iter::once(prefs.format)
            .chain(crate::capture::shot::Format::ALL.into_iter().filter(|f| *f != prefs.format))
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
