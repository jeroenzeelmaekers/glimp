//! What a drag on the stage does: draws a mark, selects and adjusts one, or sets the crop.

use rune::{Phase, TextEdit, Tx};

use super::annot::{Annotation, Grab, PALETTE, Tool, WIDTHS};
use super::{Action, Editor, annot, patch_for};

/// A crop smaller than this on either side is a slip, not a choice.
pub(super) const MIN_CROP: f32 = 8.0;
/// How far from a handle's centre a press still takes it, in stage points: a 20 pt target, the
/// smallest the HIG allows, around a 10 pt handle.
const HANDLE_REACH: f32 = 10.0;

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
pub(super) fn crop_edge_at([x, y, w, h]: [f32; 4], p: [f32; 2], reach: f32) -> Option<usize> {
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

pub(super) fn on_stage_drag(s: &mut Editor, d: &mut rune::Drag, tx: &mut Tx) {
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
