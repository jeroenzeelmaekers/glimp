use rune::TextEdit;

use crate::capture::shot::Shot;

use super::annot::{Annotation, PALETTE, Tool};
use super::gestures::{MIN_CROP, crop_edge_at};
use super::render::{BACKDROPS, Backdrop, PADDINGS};
use super::transform::Turn;
use super::{
    DEFAULT_SIZE, Editor, MAX_ZOOM, MIN_SIZE, Pop, STAGE_PAD, TOOLBAR_H, ZOOM_STEP, annot, export, fit_scale, init,
    view, window_size_for,
};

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

fn runtime(e: Editor) -> rune::Runtime<Editor> {
    let mut rt = rune::Runtime::new(
        e,
        view,
        DEFAULT_SIZE,
        rune::Env {
            system_dark: true,
            scale: 2.0,
        },
    );
    rt.frame(0.0);
    rt
}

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
    assert_eq!(
        rt.state.popover,
        Some(Pop::Style),
        "picking a colour leaves the popover open"
    );
    drag(&mut rt, [160.0, 120.0], [240.0, 180.0]);
    assert_eq!(
        (rt.state.popover, rt.state.doc.items.len()),
        (None, 0),
        "a press outside only closes it"
    );
    drag(&mut rt, [160.0, 120.0], [240.0, 180.0]);
    let rect = &rt.state.doc.items[0];
    assert_eq!(
        (rect.tool, rect.color, rect.width, rect.filled),
        (Tool::Rect, PALETTE[4].1, 7.0, true)
    );
}

#[test]
fn a_stray_click_draws_nothing_and_undo_is_a_toolbar_button() {
    let mut rt = runtime(loaded());
    let (x, y) = at(&rt, [200.0, 150.0]);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    assert!(
        rt.state.doc.items.is_empty(),
        "a click with the arrow tool is not an arrow"
    );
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
    assert_eq!(
        rt.state.doc.items.iter().map(|a| a.number).collect::<Vec<_>>(),
        [1, 2, 3]
    );
}

#[test]
fn select_picks_moves_and_deletes() {
    let mut e = loaded();
    line(&mut e, [100.0, 100.0], [200.0, 100.0]);
    line(&mut e, [100.0, 200.0], [200.0, 200.0]);
    e.set_tool(Tool::Select);
    let mut rt = runtime(e);
    drag(&mut rt, [150.0, 100.0], [150.0, 130.0]);
    assert_eq!(rt.state.selected, Some(0));
    assert!(
        annot::dist(rt.state.doc.items[0].a, [100.0, 130.0]) < 1.0,
        "{:?}",
        rt.state.doc.items[0].a
    );
    assert_eq!(rt.state.doc.items[1].a, [100.0, 200.0], "the other line stayed");
    assert!(
        rt.find("selection").is_some() && rt.find("handle-1").is_some(),
        "the selection shows its outline and handles"
    );
    click(&mut rt, "Delete");
    assert_eq!(rt.state.doc.items.len(), 1);
    assert_eq!(rt.state.selected, None);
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
    assert_eq!(
        (rt.state.tool, rt.state.selected),
        (Tool::Arrow, Some(0)),
        "the new arrow keeps its handles"
    );
    assert!(rt.find("handle-1").is_some());
    drag(&mut rt, [200.0, 100.0], [260.0, 160.0]);
    drag(&mut rt, [140.0, 115.0], [140.0, 155.0]);
    assert_eq!(rt.state.doc.items.len(), 1, "neither drag drew a second arrow");
    let arrow = &rt.state.doc.items[0];
    assert!(
        annot::dist(arrow.a, [100.0, 140.0]) < 1.0 && annot::dist(arrow.b, [260.0, 200.0]) < 1.0,
        "{arrow:?}"
    );
    drag(&mut rt, [300.0, 50.0], [350.0, 80.0]);
    assert_eq!((rt.state.doc.items.len(), rt.state.selected), (2, Some(1)));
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
    assert_eq!(
        (rt.state.tool, rt.state.selected, rt.state.doc.items.len()),
        (Tool::Arrow, Some(0), 1)
    );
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
    assert_eq!(
        rt.state.doc.items[1].rect(),
        [150.0, 140.0, 150.0, 110.0],
        "its corner handle resized it"
    );
}

#[test]
fn pen_strokes_and_counters_do_not_take_the_selection() {
    let mut e = loaded();
    e.set_tool(Tool::Pen);
    let mut rt = runtime(e);
    drag(&mut rt, [100.0, 100.0], [200.0, 100.0]);
    drag(&mut rt, [150.0, 100.0], [150.0, 160.0]);
    assert_eq!(
        (rt.state.doc.items.len(), rt.state.selected),
        (2, None),
        "strokes can cross"
    );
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
    assert_eq!(
        (rt.state.doc.items[0].color, rt.state.doc.items[0].width),
        (PALETTE[4].1, 7.0)
    );
    rt.state.popover = None;
    rt.invalidate();
    rt.frame(0.0);
    press(&mut rt, [110.0, 110.0]);
    assert!(rt.state.doc.items.is_empty());
    assert_eq!(rt.state.field.text, "Look here");
    assert_eq!(
        rt.state.typing.as_ref().map(|a| (a.a, a.color)),
        Some(([100.0, 100.0], PALETTE[4].1))
    );
    rt.state.field = TextEdit::new("Look there");
    rt.state.commit_text();
    assert_eq!(rt.state.doc.items[0].text, "Look there");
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
    assert_eq!(
        (rt.state.doc.items[0].color, rt.state.doc.items[0].width),
        (PALETTE[3].1, 2.0)
    );
    rt.state.undo();
    rt.state.undo();
    assert_eq!(
        (rt.state.doc.items[0].color, rt.state.doc.items[0].width),
        ([0, 0, 0], 4.0)
    );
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
    assert_eq!(
        e.crop_draft,
        Some([0.0, 0.0, 400.0, 300.0]),
        "cropping starts from the whole image"
    );
    let mut rt = runtime(e);
    drag(&mut rt, [50.0, 40.0], [250.0, 190.0]);
    let draft = rt.state.crop_draft.unwrap();
    assert!(
        annot::dist([draft[0], draft[1]], [50.0, 40.0]) < 1.0
            && (draft[2] - 200.0).abs() < 1.0
            && (draft[3] - 150.0).abs() < 1.0,
        "{draft:?}"
    );
    assert!(rt.find("crop").is_some(), "the crop rectangle is drawn");
    assert_eq!(rt.state.doc.crop, None, "nothing is cropped until it is applied");
    click(&mut rt, "crop-apply");
    assert_eq!(rt.state.doc.crop, Some(draft));
    assert_eq!(rt.state.tool, Tool::Select);
    assert_eq!(rt.state.view_rect(), draft, "the stage now shows the crop");
    assert_eq!(
        rt.state.doc.items[0].a,
        [100.0, 100.0],
        "annotations keep their image coordinates"
    );
    rt.state.set_tool(Tool::Line);
    rt.frame(0.0);
    drag(&mut rt, [60.0, 50.0], [120.0, 50.0]);
    assert!(
        annot::dist(rt.state.doc.items[1].a, [60.0, 50.0]) < 1.0,
        "{:?}",
        rt.state.doc.items[1].a
    );
    rt.state.undo();
    rt.state.undo();
    assert_eq!(rt.state.doc.crop, None);
}

#[test]
fn a_crop_edge_is_dragged_by_itself() {
    let mut e = loaded();
    e.set_tool(Tool::Crop);
    let mut rt = runtime(e);
    drag(&mut rt, [398.0, 150.0], [300.0, 180.0]);
    let d = rt.state.crop_draft.unwrap();
    assert!(
        d[0] == 0.0 && d[1] == 0.0 && (d[2] - 300.0).abs() < 1.0 && d[3] == 300.0,
        "only the right edge moved: {d:?}"
    );
    drag(&mut rt, [150.0, 2.0], [170.0, 60.0]);
    let d = rt.state.crop_draft.unwrap();
    assert!(
        d[0] == 0.0 && (d[1] - 60.0).abs() < 1.0 && (d[2] - 300.0).abs() < 1.0 && (d[3] - 240.0).abs() < 1.0,
        "then only the top: {d:?}"
    );
    drag(&mut rt, [0.0, 150.0], [390.0, 150.0]);
    let d = rt.state.crop_draft.unwrap();
    assert!(
        (d[2] - MIN_CROP).abs() < 1.0 && (d[0] + d[2] - 300.0).abs() < 1.0,
        "{d:?}"
    );
    drag(&mut rt, [d[0], 150.0], [-50.0, 150.0]);
    assert!(rt.state.crop_draft.unwrap()[0] == 0.0);
    assert!(
        rt.find("crop-edge-0").is_some() && rt.find("crop-edge-3").is_some(),
        "each edge has its handle"
    );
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
    e.doc.backdrop = Some(Backdrop {
        padding: 24.0,
        ..Backdrop::default()
    });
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
    let before = e.scale();
    let at = [560.0, 330.0];
    let u = [(at[0] - 500.0 - e.pan[0]) / before, (at[1] - 300.0 - e.pan[1]) / before];
    e.zoom_to(3.0, Some(at));
    let after = [500.0 + e.pan[0] + u[0] * 3.0, 300.0 + e.pan[1] + u[1] * 3.0];
    assert!(
        (after[0] - at[0]).abs() < 0.01 && (after[1] - at[1]).abs() < 0.01,
        "{after:?}"
    );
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
    rt.pointer_down(cx - 40.0, cy);
    rt.pointer_move(cx, cy);
    rt.pointer_move(cx + 40.0, cy);
    rt.pointer_up(cx + 40.0, cy);
    rt.frame(0.0);
    let a = &rt.state.doc.items[0];
    assert!(
        annot::dist(a.a, [180.0, 150.0]) < 1.0 && annot::dist(a.b, [220.0, 150.0]) < 1.0,
        "{:?} {:?}",
        a.a,
        a.b
    );
}

#[test]
fn the_toolbar_gets_its_scroll_edge_only_while_content_runs_under_it() {
    let mut rt = runtime(loaded());
    let (_, cy) = rt.find("canvas").unwrap();
    assert!(
        (cy - (TOOLBAR_H + (DEFAULT_SIZE.1 - TOOLBAR_H) / 2.0)).abs() < 1.0,
        "at rest the capture is centred below the toolbar: {cy}"
    );
    assert!(rt.find("toolbar-pocket").is_none(), "nothing is under the toolbar");
    rt.state.zoom = Some(4.0);
    rt.invalidate();
    rt.frame(0.0);
    assert!(
        rt.find("toolbar-pocket").is_some(),
        "zoomed in, the capture runs under the toolbar"
    );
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
    assert!(
        (k - (DEFAULT_SIZE.0 - 2.0 * STAGE_PAD) / 2000.0).abs() < 1e-5,
        "limited by width: {k}"
    );
}

#[test]
fn text_takes_a_style_preset_from_the_style_popover() {
    let mut e = loaded();
    e.set_tool(Tool::Text);
    let mut rt = runtime(e);
    click(&mut rt, "style-button");
    click(&mut rt, "Label");
    assert_eq!(rt.state.look, annot::Look::Label);
    rt.state.popover = None;
    rt.invalidate();
    rt.frame(0.0);
    press(&mut rt, [100.0, 100.0]);
    rt.state.field = TextEdit::new("Boxed");
    rt.state.commit_text();
    assert_eq!(rt.state.doc.items[0].look, annot::Look::Label);
    rt.invalidate();
    rt.frame(0.0);
    assert!(rt.find("text-box-0").is_some(), "the label draws its box");
    click(&mut rt, "style-button");
    click(&mut rt, "Card");
    assert_eq!(
        rt.state.doc.items[0].look,
        annot::Look::Card,
        "the selected text restyles"
    );
    rt.state.undo();
    assert_eq!(rt.state.doc.items[0].look, annot::Look::Label);
}

#[test]
fn an_arrow_is_bent_by_its_middle_handle() {
    let mut rt = runtime(loaded());
    drag(&mut rt, [100.0, 100.0], [300.0, 100.0]);
    assert!(rt.find("handle-2").is_some(), "a new arrow shows its bend handle");
    drag(&mut rt, [200.0, 100.0], [200.0, 160.0]);
    let arrow = &rt.state.doc.items[0];
    assert_eq!((arrow.a, arrow.b), ([100.0, 100.0], [300.0, 100.0]), "the ends stay");
    assert!(annot::dist(arrow.midpoint(), [200.0, 160.0]) < 1.0, "{:?}", arrow.bend);
    rt.state.undo();
    assert_eq!(rt.state.doc.items[0].bend, None);
}

#[test]
fn the_window_is_sized_to_the_capture_within_bounds() {
    assert_eq!(window_size_for((100.0, 80.0)), MIN_SIZE);
    assert_eq!(window_size_for((5000.0, 4000.0)), (1440.0, 900.0));
}

#[test]
fn rotating_turns_the_image_and_its_marks_and_undo_turns_them_back() {
    let mut e = loaded();
    line(&mut e, [10.0, 20.0], [110.0, 20.0]);
    e.doc.crop = Some([0.0, 0.0, 200.0, 100.0]);
    e.turn(Turn::Right);
    assert_eq!(e.image_size(), (300.0, 400.0));
    assert_eq!((e.doc.items[0].a, e.doc.items[0].b), ([280.0, 10.0], [280.0, 110.0]));
    assert_eq!(e.doc.crop, Some([200.0, 0.0, 100.0, 200.0]));
    e.turn(Turn::FlipH);
    assert_eq!(e.doc.items[0].a, [20.0, 10.0]);
    e.undo();
    e.undo();
    assert_eq!(e.image_size(), (400.0, 300.0));
    assert_eq!(e.doc.items[0].a, [10.0, 20.0]);
    e.redo();
    assert_eq!(e.image_size(), (300.0, 400.0), "redo turns it again");
}

#[test]
fn resizing_keeps_the_marks_where_they_are_and_is_undoable() {
    let mut e = loaded();
    line(&mut e, [10.0, 20.0], [110.0, 20.0]);
    assert!(e.resize_percent(50));
    let shot = e.shot.as_ref().unwrap();
    assert_eq!((shot.width, shot.height), (200, 150));
    assert_eq!(e.image_size(), (400.0, 300.0), "the canvas keeps its size in points");
    assert_eq!(e.doc.items[0].a, [10.0, 20.0]);
    let (shot, doc) = e.snapshot().unwrap();
    assert_eq!(export(&shot, &doc).unwrap().width, 200);
    e.undo();
    assert_eq!(e.shot.as_ref().map(|s| s.width), Some(400));
    assert!(!e.resize_to(0), "nothing to resize to");
}

#[test]
fn the_image_popover_rotates_and_resizes_to_typed_pixels() {
    let mut rt = runtime(loaded());
    click(&mut rt, "image-button");
    assert_eq!(rt.state.popover, Some(Pop::Image));
    assert_eq!(
        (rt.state.size_w.text.as_str(), rt.state.size_h.text.as_str()),
        ("400", "300")
    );
    click(&mut rt, "Rotate Left");
    assert_eq!(rt.state.image_size(), (300.0, 400.0));
    rt.state.size_w = TextEdit::new("150");
    rt.state.width_typed();
    assert_eq!(rt.state.size_h.text, "200", "the height follows the width");
    rt.invalidate();
    rt.frame(0.0);
    click(&mut rt, "size-apply");
    assert_eq!(rt.state.shot.as_ref().map(|s| (s.width, s.height)), Some((150, 200)));
}

#[test]
fn found_text_is_covered_in_one_undo_step() {
    let mut e = loaded();
    let rects = [[10.0, 10.0, 50.0, 20.0], [10.0, 40.0, 50.0, 20.0]];
    assert_eq!(e.cover(Tool::Blur, &rects), 2);
    assert_eq!(e.doc.items[1].rect(), rects[1]);
    assert!(e.patches.iter().all(Option::is_some), "each box is blurred");
    e.undo();
    assert!(e.doc.items.is_empty());
    assert_eq!(e.cover(Tool::Blur, &[]), 0);
    assert!(e.undo_stack.is_empty(), "finding nothing adds no step");
}

#[test]
fn a_text_only_area_looks_for_text_instead_of_covering_it_all() {
    let mut e = loaded();
    e.set_tool(Tool::Pixelate);
    e.text_only = true;
    let mut rt = runtime(e);
    click(&mut rt, "style-button");
    assert!(
        rt.find("redact-sensitive").is_some(),
        "redaction tools offer the sensitive pass"
    );
    rt.state.popover = None;
    rt.invalidate();
    rt.frame(0.0);
    drag(&mut rt, [50.0, 50.0], [200.0, 120.0]);
    assert!(rt.state.doc.items.is_empty());
    assert!(rt.state.scanning, "the area is read for text");
}

#[test]
#[ignore = "loads Vision's text model, which takes most of a minute; run with --ignored"]
fn vision_finds_the_email_in_rendered_text() {
    let blank = Shot::new(640, 80, vec![255; 640 * 80 * 4], 1.0);
    let mut line = Annotation::new(Tool::Text, [10.0, 24.0], [0, 0, 0], 4.0);
    line.text = "write to jane.doe@example.com today".into();
    let rendered = super::render::flatten(&blank, &[line]).unwrap();
    let lines = crate::platform::text::recognize(&rendered).unwrap();
    let rects = super::redact::boxes(&lines, None);
    assert_eq!(rects.len(), 1, "{lines:?}");
    let [x, y, w, _] = rects[0];
    assert!(x > 80.0 && x + w < 520.0 && y > 10.0 && y < 40.0, "{rects:?}");
}

#[test]
fn an_added_image_is_moved_resized_rotated_and_undone_like_any_mark() {
    let mut e = loaded();
    e.add_picture(Shot::new(100, 50, vec![0; 100 * 50 * 4], 1.0));
    assert_eq!(e.selected, Some(0));
    assert_eq!(e.doc.items[0].rect(), [150.0, 125.0, 100.0, 50.0]);
    assert!(e.patches[0].is_some(), "it is shown on the stage");
    let mut rt = runtime(e);
    drag(&mut rt, [200.0, 150.0], [220.0, 160.0]);
    assert_eq!(
        rt.state.doc.items[0].rect(),
        [170.0, 135.0, 100.0, 50.0],
        "dragged by its body"
    );
    drag(&mut rt, [270.0, 185.0], [300.0, 200.0]);
    assert_eq!(
        rt.state.doc.items[0].rect(),
        [170.0, 135.0, 130.0, 65.0],
        "and by a corner"
    );
    rt.state.turn(Turn::Right);
    let picture = rt.state.doc.items[0].picture.as_ref().unwrap();
    assert_eq!(
        (picture.shot.width, picture.shot.height),
        (50, 100),
        "its pixels turn too"
    );
    for _ in 0..4 {
        rt.state.undo();
    }
    assert!(rt.state.doc.items.is_empty());
}
