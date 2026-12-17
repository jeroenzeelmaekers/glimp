pub mod annot;
mod combine;
mod demo;
mod gestures;
pub mod project;
mod redact;
pub mod render;
mod stage;
#[cfg(test)]
mod tests;
mod toolbar;
mod transform;
mod typeset;

pub use demo::{
    demo, demo_backdrop, demo_crop, demo_image, demo_select, demo_style, render_demo, render_demo_backdrop,
};

use rune::{Cx, El, Key, KeyEvent, Pixels, TextEdit, Tx, el};

use crate::capture::shot::Shot;
use crate::ui::theme::Theme;
use crate::{hub, platform};

use annot::{Annotation, Grab, Look, PALETTE, Tool, WIDTHS};
pub use combine::{add_image, paste as paste_image};
use render::Backdrop;
use stage::stage;
use toolbar::{backdrop_popover, image_popover, runs_under_toolbar, style_popover, toolbar, toolbar_pocket};
pub use transform::Turn;

pub const TOOLBAR_H: f32 = 52.0;
pub const MIN_SIZE: (f32, f32) = (900.0, 420.0);
pub const DEFAULT_SIZE: (f32, f32) = (1040.0, 760.0);
const STAGE_PAD: f32 = 24.0;
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Doc {
    pub items: Vec<Annotation>,
    pub crop: Option<[f32; 4]>,
    pub backdrop: Option<Backdrop>,
}

struct Step {
    doc: Doc,
    shot: Option<Shot>,
}

struct Patch {
    tool: Tool,
    rect: [f32; 4],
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
            place: [
                x as f32 / shot.scale,
                y as f32 / shot.scale,
                w as f32 / shot.scale,
                h as f32 / shot.scale,
            ],
            pixels: Pixels::from_rgba(w as u32, h as u32, pixels),
        }),
        Tool::Image => ann.picture.as_ref().map(|picture| Patch {
            tool: ann.tool,
            rect,
            place: rect,
            pixels: picture.pixels.clone(),
        }),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pop {
    Style,
    Background,
    Image,
}

#[derive(Clone, Copy, PartialEq)]
enum Action {
    None,
    Move { last: [f32; 2], changed: bool },
    Resize { grab: Grab, changed: bool },
    CropNew { anchor: [f32; 2] },
    CropMove { last: [f32; 2] },
    CropEdge { edge: usize },
}

pub struct Editor {
    pub shot: Option<Shot>,
    pixels: Pixels,
    pub tool: Tool,
    pub color: usize,
    pub width: usize,
    pub fill: bool,
    pub look: Look,
    pub doc: Doc,
    undo_stack: Vec<Step>,
    redo_stack: Vec<Step>,
    patches: Vec<Option<Patch>>,
    draft: Option<Annotation>,
    draft_patch: Option<Patch>,
    pub selected: Option<usize>,
    action: Action,
    pub crop_draft: Option<[f32; 4]>,
    typing: Option<Annotation>,
    field: TextEdit,
    pub title: String,
    pub popover: Option<Pop>,
    pub zoom: Option<f32>,
    pub pan: [f32; 2],
    stage_size: (f32, f32),
    size_w: TextEdit,
    size_h: TextEdit,
    pub text_only: bool,
    scanning: bool,
    pub history: Option<std::path::PathBuf>,
}

pub fn init() -> Editor {
    Editor {
        shot: None,
        pixels: Pixels::new(),
        tool: Tool::Arrow,
        color: 0,
        width: 1,
        fill: false,
        look: Look::Plain,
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
        size_w: TextEdit::new(""),
        size_h: TextEdit::new(""),
        text_only: false,
        scanning: false,
        history: None,
    }
}

impl Editor {
    pub fn load(&mut self, shot: Shot) {
        self.load_titled(shot, "Screenshot".into());
    }

    pub fn load_titled(&mut self, shot: Shot, title: String) {
        let (tool, color, width, fill) = (self.tool, self.color, self.width, self.fill);
        let (look, text_only) = (self.look, self.text_only);
        *self = init();
        (self.look, self.text_only) = (look, text_only);
        self.title = title;
        (self.tool, self.color, self.width, self.fill) =
            (if tool == Tool::Crop { Tool::Arrow } else { tool }, color, width, fill);
        self.pixels = Pixels::from_shared(shot.width, shot.height, shot.rgba.clone());
        self.shot = Some(shot);
    }

    pub fn unload(&mut self) {
        let (tool, color, width, fill) = (self.tool, self.color, self.width, self.fill);
        let (look, text_only) = (self.look, self.text_only);
        *self = init();
        (self.look, self.text_only) = (look, text_only);
        (self.tool, self.color, self.width, self.fill) =
            (if tool == Tool::Crop { Tool::Arrow } else { tool }, color, width, fill);
    }

    fn image_size(&self) -> (f32, f32) {
        self.shot.as_ref().map_or((1.0, 1.0), Shot::point_size)
    }

    pub fn view_rect(&self) -> [f32; 4] {
        let (iw, ih) = self.image_size();
        match self.doc.crop {
            Some(crop) if self.tool != Tool::Crop => crop,
            _ => [0.0, 0.0, iw, ih],
        }
    }

    fn checkpoint(&mut self) {
        let step = self.step();
        self.undo_stack.push(step);
        self.redo_stack.clear();
    }

    fn step(&self) -> Step {
        Step {
            doc: self.doc.clone(),
            shot: self.shot.clone(),
        }
    }

    fn restore(&mut self, step: Step) -> Step {
        let current = self.step();
        self.doc = step.doc;
        let same = match (&step.shot, &self.shot) {
            (Some(a), Some(b)) => std::sync::Arc::ptr_eq(&a.rgba, &b.rgba) && a.scale == b.scale,
            (a, b) => a.is_none() && b.is_none(),
        };
        if !same && let Some(shot) = step.shot {
            self.set_shot(shot);
        }
        current
    }

    fn set_shot(&mut self, shot: Shot) {
        self.pixels = Pixels::from_shared(shot.width, shot.height, shot.rgba.clone());
        self.shot = Some(shot);
        self.patches.clear();
        self.sync();
        self.fill_size_fields();
    }

    fn sync(&mut self) {
        let Some(shot) = &self.shot else { return };
        self.patches.resize_with(self.doc.items.len(), || None);
        for (slot, ann) in self.patches.iter_mut().zip(&self.doc.items) {
            let fresh = slot
                .as_ref()
                .is_some_and(|p| p.tool == ann.tool && p.rect == ann.rect());
            if !fresh {
                *slot = patch_for(shot, ann);
            }
        }
        if self.selected.is_some_and(|i| i >= self.doc.items.len()) {
            self.selected = None;
        }
    }

    pub fn place(&mut self, ann: Annotation) {
        self.checkpoint();
        self.doc.items.push(ann);
        self.sync();
    }

    pub fn commit_text(&mut self) {
        if let Some(mut ann) = self.typing.take() {
            ann.text = std::mem::take(&mut self.field.text).trim_end().to_string();
            self.field = TextEdit::new("");
            if !ann.is_degenerate() {
                self.doc.items.push(ann);
                self.sync();
                self.selected = Some(self.doc.items.len() - 1);
            }
        }
    }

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

    fn selected_text(&self) -> Option<usize> {
        self.selected
            .filter(|i| self.doc.items.get(*i).is_some_and(|a| a.tool == Tool::Text))
    }

    pub fn undo(&mut self) {
        if self.typing.take().is_some() {
            self.field = TextEdit::new("");
        }
        if let Some(previous) = self.undo_stack.pop() {
            let current = self.restore(previous);
            self.redo_stack.push(current);
            self.after_history();
        }
    }

    pub fn redo(&mut self) {
        if let Some(next) = self.redo_stack.pop() {
            let current = self.restore(next);
            self.undo_stack.push(current);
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
        if tool != Tool::Select {
            self.selected = None;
        }
        self.crop_draft = (tool == Tool::Crop).then(|| self.doc.crop.unwrap_or_else(|| self.full()));
        self.tool = tool;
    }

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
        let selected = self
            .selected
            .map(|i| &self.doc.items[i])
            .filter(|a| a.tool.can_fill())
            .map(|a| a.filled);
        match selected {
            Some(filled) => {
                self.fill = !filled;
                self.restyle(|a| a.filled = !filled);
            }
            None => self.fill = !self.fill,
        }
    }

    fn set_look(&mut self, look: Look) {
        self.look = look;
        if let Some(typing) = &mut self.typing {
            typing.look = look;
        } else if self.selected_text().is_some() {
            self.restyle(|a| a.look = look);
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
        self.doc
            .items
            .iter()
            .filter(|a| a.tool == Tool::Counter)
            .map(|a| a.number)
            .max()
            .unwrap_or(0)
            + 1
    }

    fn hit(&self, p: [f32; 2], slop: f32) -> Option<usize> {
        (0..=2u8).rev().find_map(|layer| {
            self.doc
                .items
                .iter()
                .enumerate()
                .rev()
                .find(|(_, a)| a.tool.layer() == layer && a.hit(p, slop))
                .map(|(i, _)| i)
        })
    }

    fn snapshot(&mut self) -> Option<(Shot, Doc)> {
        self.commit_text();
        Some((self.shot.clone()?, self.doc.clone()))
    }
}

fn export(shot: &Shot, doc: &Doc) -> Result<Shot, String> {
    render::export(shot, &doc.items, doc.crop, doc.backdrop.as_ref())
}

pub fn window_size_for(points: (f32, f32)) -> (f32, f32) {
    (
        (points.0 + 2.0 * STAGE_PAD).clamp(MIN_SIZE.0, 1440.0),
        (points.1 + 2.0 * STAGE_PAD + TOOLBAR_H).clamp(MIN_SIZE.1, 900.0),
    )
}

pub const MIN_ZOOM: f32 = 0.1;
pub const MAX_ZOOM: f32 = 16.0;
const ZOOM_STEP: f32 = 1.25;

impl Editor {
    fn content_size(&self) -> (f32, f32) {
        let [_, _, vw, vh] = self.view_rect();
        let pad = self
            .doc
            .backdrop
            .filter(|_| self.tool != Tool::Crop)
            .map_or(0.0, |b| b.padding);
        (vw + 2.0 * pad, vh + 2.0 * pad)
    }

    fn fit(&self) -> f32 {
        let (w, h) = self.stage_size;
        let (cw, ch) = self.content_size();
        if w <= 0.0 || h <= 0.0 {
            return 1.0;
        }
        ((w - 2.0 * STAGE_PAD).max(1.0) / cw)
            .min((h - 2.0 * STAGE_PAD).max(1.0) / ch)
            .min(1.0)
    }

    pub fn scale(&self) -> f32 {
        self.zoom.unwrap_or_else(|| self.fit())
    }

    fn clamped_pan(&self, pan: [f32; 2], k: f32) -> [f32; 2] {
        let (cw, ch) = self.content_size();
        let (w, h) = self.stage_size;
        let room = |content: f32, stage: f32| ((content * k - stage) / 2.0 + STAGE_PAD).max(0.0);
        let (rx, ry) = (room(cw, w), room(ch, h));
        [pan[0].clamp(-rx, rx), pan[1].clamp(-ry, ry)]
    }

    pub fn zoom_to(&mut self, k: f32, at: Option<[f32; 2]>) {
        let old = self.scale();
        let k = k.clamp(MIN_ZOOM, MAX_ZOOM);
        let (w, h) = self.stage_size;
        let at = at.unwrap_or([w / 2.0, h / 2.0]);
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

    pub fn actual_size(&mut self) {
        self.zoom = Some(1.0);
        self.pan = self.clamped_pan(self.pan, 1.0);
    }

    pub fn zoom_to_fit(&mut self) {
        self.zoom = None;
        self.pan = [0.0, 0.0];
    }

    fn pan_by(&mut self, d: [f32; 2]) -> bool {
        let k = self.scale();
        let next = self.clamped_pan([self.pan[0] + d[0], self.pan[1] + d[1]], k);
        let moved = next != self.pan;
        self.pan = next;
        moved
    }
}

pub fn fit_scale(content: (f32, f32), window: (f32, f32)) -> f32 {
    let room = (
        (window.0 - 2.0 * STAGE_PAD).max(1.0),
        (window.1 - TOOLBAR_H - 2.0 * STAGE_PAD).max(1.0),
    );
    (room.0 / content.0).min(room.1 / content.1).min(1.0)
}

fn folder_name(dir: &std::path::Path) -> String {
    dir.file_name()
        .map_or_else(|| dir.display().to_string(), |n| n.to_string_lossy().into_owned())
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

fn save_to(shot: Shot, doc: Doc, path: std::path::PathBuf) {
    let format = crate::capture::shot::Format::from_id(
        &path
            .extension()
            .map(|e| e.to_string_lossy().into_owned())
            .unwrap_or_default(),
    );
    std::thread::spawn(
        move || match export(&shot, &doc).and_then(|flat| flat.save(&path, format)) {
            Ok(()) => hub::toast_done(format!(
                "Saved to {}",
                path.parent().map_or_else(String::new, folder_name)
            )),
            Err(err) => hub::toast_error(format!("Couldn't save: {err}")),
        },
    );
}

pub fn save(s: &mut Editor, tx: &mut Tx) {
    let Some((shot, doc)) = s.snapshot() else { return };
    let prefs = hub::prefs();
    save_to(
        shot,
        doc,
        crate::capture::file::default_path(&prefs.save_dir, &prefs.file_prefix, prefs.format),
    );
    tx.close_window();
}

pub fn save_as(s: &mut Editor, tx: &mut Tx) {
    s.commit_text();
    let prefs = hub::prefs();
    let options = rune::FileDialogOptions {
        title: "Save Screenshot".into(),
        directory: Some(prefs.save_dir.clone()),
        file_name: Some(crate::capture::file::file_name(
            &prefs.file_prefix,
            &platform::timestamp(),
            prefs.format,
        )),
        filters: std::iter::once(prefs.format)
            .chain(
                crate::capture::shot::Format::ALL
                    .into_iter()
                    .filter(|f| *f != prefs.format),
            )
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
            'v' => combine::paste(s),
            's' if ev.mods.shift => save_as(s, tx),
            's' => save(s, tx),
            'd' => s.duplicate_selected(),
            '=' | '+' => s.zoom_in(),
            '-' => s.zoom_out(),
            '0' => s.actual_size(),
            '9' => s.zoom_to_fit(),
            'w' => tx.close_window(),
            'r' if ev.mods.shift => s.find_text(s.redact_tool(), None),
            'l' => s.turn(Turn::Left),
            'r' => s.turn(Turn::Right),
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
    let leading = cx.chrome_insets().leading.max(78.0) + 8.0;
    let window = cx.window_size();
    let mut root = el()
        .key("editor")
        .w_full()
        .h_full()
        .fill(t.under_page)
        .child(stage(s, &t, window));
    if runs_under_toolbar(s, window) {
        root = root.child(toolbar_pocket(&t));
    }
    root = root.child(toolbar(s, &t, leading));
    match s.popover {
        _ if s.tool == Tool::Crop => {}
        Some(Pop::Style) => root = root.child(style_popover(s, &t)),
        Some(Pop::Background) => root = root.child(backdrop_popover(s, &t)),
        Some(Pop::Image) => root = root.child(image_popover(s, &t)),
        None => {}
    }
    root
}
