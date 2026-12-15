use std::sync::Arc;

use rune::Cursor;

use crate::capture::Mode;
use crate::picker::snap::EdgeMap;
use crate::platform::screen::WindowInfo;

use super::geometry::{Edges, Lock, drag_rect, handle_at, locked_rect, resized_locked, window_under, windows_on};
use super::{Picker, Scrolling, view};

const B: (f32, f32) = (800.0, 600.0);

#[test]
fn drag_rect_normalises_any_direction() {
    assert_eq!(
        drag_rect((10.0, 10.0), (110.0, 60.0), B, false, false),
        [10.0, 10.0, 100.0, 50.0]
    );
    assert_eq!(
        drag_rect((110.0, 60.0), (10.0, 10.0), B, false, false),
        [10.0, 10.0, 100.0, 50.0]
    );
}

#[test]
fn drag_rect_stays_on_the_display() {
    assert_eq!(
        drag_rect((700.0, 500.0), (900.0, 700.0), B, false, false),
        [700.0, 500.0, 100.0, 100.0]
    );
    assert_eq!(
        drag_rect((50.0, 50.0), (-20.0, -20.0), B, false, false),
        [0.0, 0.0, 50.0, 50.0]
    );
}

#[test]
fn shift_squares_and_option_centres() {
    assert_eq!(
        drag_rect((100.0, 100.0), (200.0, 140.0), B, true, false),
        [100.0, 100.0, 100.0, 100.0]
    );
    assert_eq!(
        drag_rect((300.0, 300.0), (240.0, 280.0), B, true, false),
        [240.0, 240.0, 60.0, 60.0],
        "up and left stays square"
    );
    assert_eq!(
        drag_rect((300.0, 300.0), (350.0, 320.0), B, false, true),
        [250.0, 280.0, 100.0, 40.0],
        "grown from the centre"
    );
    assert_eq!(
        drag_rect((300.0, 300.0), (350.0, 320.0), B, true, true),
        [250.0, 250.0, 100.0, 100.0]
    );
}

#[test]
fn windows_are_clipped_to_the_display_in_its_own_points() {
    let windows = [
        WindowInfo {
            id: 7,
            bounds: [1900.0, 100.0, 400.0, 300.0],
        },
        WindowInfo {
            id: 8,
            bounds: [100.0, 100.0, 300.0, 200.0],
        },
    ];
    let second = windows_on(&windows, [1920.0, 0.0, 1920.0, 1080.0]);
    assert_eq!(second, vec![(7, [0.0, 100.0, 380.0, 300.0])]);
    let first = windows_on(&windows, [0.0, 0.0, 1920.0, 1080.0]);
    assert_eq!(first.len(), 2);
    assert_eq!(first[0], (7, [1900.0, 100.0, 20.0, 300.0]));
}

#[test]
fn window_mode_picks_the_front_most_window_and_space_toggles() {
    let mut p = Picker::new([0.0, 0.0, 800.0, 600.0]);
    p.begin(
        Mode::Area,
        vec![(1, [100.0, 100.0, 200.0, 200.0]), (2, [0.0, 0.0, 800.0, 600.0])],
    );
    assert_eq!(window_under(&p.windows, 150.0, 150.0), Some(0));
    assert_eq!(window_under(&p.windows, 10.0, 10.0), Some(1));
    p.pointer = Some([150.0, 150.0]);
    p.toggle_window_mode();
    assert_eq!(
        (p.mode, p.over),
        (Mode::Window, Some(0)),
        "the window under the pointer lights up at once"
    );
    p.toggle_window_mode();
    assert_eq!((p.mode, p.over), (Mode::Area, None));
    p.begin(Mode::Region, vec![(1, [100.0, 100.0, 200.0, 200.0])]);
    p.toggle_window_mode();
    p.toggle_window_mode();
    assert_eq!(p.mode, Mode::Region, "a region capture returns to region");
    let mut rt = rune::Runtime::new(
        p,
        view,
        B,
        rune::Env {
            system_dark: true,
            scale: 2.0,
        },
    );
    rt.state.mode = Mode::Window;
    rt.frame(0.0);
    rt.pointer_move(150.0, 150.0);
    rt.frame(0.0);
    assert_eq!(rt.cursor(), Cursor::Default, "picking a window uses the arrow");
    let mut p = std::mem::replace(&mut rt.state, Picker::new([0.0; 4]));
    p.mode = Mode::Fullscreen;
    p.toggle_window_mode();
    assert_eq!(p.mode, Mode::Fullscreen, "fullscreen has no window mode");
}

fn runtime() -> rune::Runtime<Picker> {
    let mut p = Picker::new([0.0, 0.0, 800.0, 600.0]);
    p.begin(Mode::Area, Vec::new());
    let mut rt = rune::Runtime::new(
        p,
        view,
        B,
        rune::Env {
            system_dark: true,
            scale: 2.0,
        },
    );
    rt.frame(0.0);
    rt
}

#[test]
fn the_cross_pointer_and_coordinates_follow_the_pointer() {
    let mut rt = runtime();
    assert!(
        rt.find("coordinates").is_none(),
        "nothing until the pointer is on this display"
    );
    rt.pointer_move(320.0, 240.0);
    rt.frame(0.0);
    assert_eq!(rt.state.pointer, Some([320.0, 240.0]));
    assert!(rt.find("coordinates").is_some());
    assert!(
        rt.find("cross-v").is_none() && rt.find("cross-h").is_none(),
        "no guide lines"
    );
    assert_eq!(rt.cursor(), Cursor::Crosshair, "the system's precise-selection pointer");
}

#[test]
fn dragging_selects_an_area_with_its_size_at_the_pointer() {
    let mut rt = runtime();
    rt.pointer_down(100.0, 80.0);
    rt.pointer_move(300.0, 200.0);
    rt.frame(0.0);
    assert_eq!(
        rt.state.sel,
        Some([100.0, 80.0, 200.0, 120.0]),
        "the selection follows the drag"
    );
    assert!(rt.find("size").is_some(), "with its size readout");
    assert!(rt.find("coordinates").is_none(), "which replaces the coordinates");
    rt.pointer_up(300.0, 200.0);
    rt.frame(0.0);
    assert_eq!(
        rt.state.sel,
        Some([100.0, 80.0, 200.0, 120.0]),
        "released, the selection waits to be adjusted"
    );
    assert!(rt.state.adjusting && !rt.state.dragging);
    assert!(
        rt.find("adjust-bar").is_some() && rt.find("handle-0").is_some(),
        "with its handles and Capture bar"
    );
}

fn waiting() -> rune::Runtime<Picker> {
    let mut p = Picker::new([0.0, 0.0, 800.0, 600.0]);
    p.begin(Mode::Area, Vec::new());
    let mut rt = rune::Runtime::new(
        p,
        view,
        B,
        rune::Env {
            system_dark: true,
            scale: 2.0,
        },
    );
    rt.frame(0.0);
    rt.pointer_down(200.0, 150.0);
    rt.pointer_move(300.0, 250.0);
    rt.pointer_move(500.0, 350.0);
    rt.pointer_up(500.0, 350.0);
    rt.frame(0.0);
    assert_eq!(rt.state.sel, Some([200.0, 150.0, 300.0, 200.0]));
    rt
}

fn drag(rt: &mut rune::Runtime<Picker>, from: (f32, f32), to: (f32, f32)) {
    rt.pointer_down(from.0, from.1);
    rt.pointer_move((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0);
    rt.pointer_move(to.0, to.1);
    rt.pointer_up(to.0, to.1);
    rt.frame(0.0);
}

#[test]
fn an_edge_handle_moves_only_that_edge() {
    let mut rt = waiting();
    drag(&mut rt, (500.0, 250.0), (560.0, 230.0));
    assert_eq!(
        rt.state.sel,
        Some([200.0, 150.0, 360.0, 200.0]),
        "the right edge moved; the height didn't"
    );
    assert!(rt.state.adjusting, "still waiting");
}

#[test]
fn a_corner_handle_moves_two_edges() {
    let mut rt = waiting();
    drag(&mut rt, (203.0, 148.0), (150.0, 100.0));
    assert_eq!(rt.state.sel, Some([150.0, 100.0, 350.0, 250.0]));
}

#[test]
fn a_corner_handle_snaps_both_its_edges_to_a_panels_corner() {
    let mut rt = waiting();
    let luma = (0..800 * 600)
        .map(|i| if i % 800 >= 150 && i / 800 >= 100 { 100 } else { 255 })
        .collect();
    rt.state.edges = Some(Arc::new(EdgeMap::from_luma(800, 600, 1.0, luma)));
    for to in [(153.0, 97.0), (146.0, 105.0), (154.0, 104.0), (145.0, 95.0)] {
        let [x, y, ..] = rt.state.sel.unwrap();
        rt.pointer_down(x + 1.0, y + 1.0);
        rt.pointer_move(180.0, 130.0);
        rt.pointer_move(to.0, to.1);
        rt.frame(0.0);
        assert_eq!(rt.state.sel, Some([150.0, 100.0, 350.0, 250.0]), "dragged to {to:?}");
        assert!(rt.state.lit[0] && rt.state.lit[2], "left and top are lit at {to:?}");
        rt.pointer_up(to.0, to.1);
        rt.frame(0.0);
        drag(&mut rt, (150.0, 100.0), (200.0, 150.0));
    }
}

#[test]
fn dragging_inside_moves_the_selection() {
    let mut rt = waiting();
    drag(&mut rt, (350.0, 250.0), (400.0, 280.0));
    assert_eq!(rt.state.sel, Some([250.0, 180.0, 300.0, 200.0]));
}

#[test]
fn a_moved_selection_snaps_to_a_window() {
    let mut p = Picker::new([0.0, 0.0, 800.0, 600.0]);
    p.begin(Mode::Area, vec![(1, [100.0, 100.0, 600.0, 400.0])]);
    p.adjusting = true;
    p.sel = Some([200.0, 150.0, 300.0, 200.0]);
    let mut rt = rune::Runtime::new(
        p,
        view,
        B,
        rune::Env {
            system_dark: true,
            scale: 2.0,
        },
    );
    rt.frame(0.0);
    drag(&mut rt, (350.0, 250.0), (255.0, 250.0));
    assert_eq!(rt.state.sel, Some([100.0, 150.0, 300.0, 200.0]));
    assert!(rt.state.lit[0], "the left edge is lit");
}

#[test]
fn a_press_outside_starts_a_new_selection() {
    let mut rt = waiting();
    drag(&mut rt, (600.0, 450.0), (700.0, 520.0));
    assert_eq!(rt.state.sel, Some([600.0, 450.0, 100.0, 70.0]));
}

#[test]
fn the_capture_bar_takes_its_own_presses() {
    let mut rt = waiting();
    let (x, y) = rt.find("adjust-capture").expect("the Capture button is shown");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    assert_eq!(rt.state.sel, Some([200.0, 150.0, 300.0, 200.0]));
}

#[test]
fn the_capture_bar_stays_on_the_display_and_off_the_selection() {
    let mut p = Picker::new([0.0, 0.0, 800.0, 600.0]);
    p.begin(Mode::Area, Vec::new());
    p.adjusting = true;
    p.sel = Some([600.0, 400.0, 190.0, 180.0]);
    let mut rt = rune::Runtime::new(
        p,
        view,
        B,
        rune::Env {
            system_dark: true,
            scale: 2.0,
        },
    );
    rt.frame(0.0);
    for key in ["adjust-size", "adjust-padding", "adjust-cancel", "adjust-capture"] {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is shown"));
        assert!(
            (0.0..=800.0).contains(&x) && (0.0..=600.0).contains(&y),
            "{key} is on the display"
        );
        assert!(y < 400.0, "{key} is above the selection, not over it");
    }
}

#[test]
fn the_size_readout_sits_outside_the_corner_being_dragged() {
    let mut rt = runtime();
    rt.pointer_down(500.0, 400.0);
    rt.pointer_move(400.0, 300.0);
    rt.pointer_move(300.0, 200.0);
    rt.frame(0.0);
    let (x, y) = rt.find("size").expect("the size is shown");
    assert!(
        x < 300.0 && y < 200.0,
        "up and to the left of the top-left corner, not over the selection"
    );
}

#[test]
fn arrows_nudge_and_the_cursor_shows_what_a_press_will_do() {
    let mut rt = waiting();
    rt.state.nudge([10.0, -1.0]);
    assert_eq!(rt.state.sel, Some([210.0, 149.0, 300.0, 200.0]));
    rt.state.nudge([1000.0, 0.0]);
    assert_eq!(rt.state.sel, Some([500.0, 149.0, 300.0, 200.0]), "kept on the display");
    let cursor_at = |rt: &mut rune::Runtime<Picker>, x: f32, y: f32| {
        rt.pointer_move(x, y);
        rt.frame(0.0);
        rt.cursor()
    };
    assert_eq!(cursor_at(&mut rt, 500.0, 149.0), Cursor::ResizeNwse, "top-left corner");
    assert_eq!(cursor_at(&mut rt, 650.0, 349.0), Cursor::ResizeNs, "bottom edge");
    assert_eq!(cursor_at(&mut rt, 650.0, 250.0), Cursor::Grab, "inside");
    assert_eq!(cursor_at(&mut rt, 100.0, 100.0), Cursor::Crosshair, "outside");
    for key in ["adjust-capture", "adjust-cancel", "adjust-padding", "adjust-size"] {
        let (x, y) = rt.find(key).expect("the bar is shown");
        assert_eq!(
            cursor_at(&mut rt, x + 4.0, y + 4.0),
            Cursor::Default,
            "the arrow over {key}"
        );
    }
}

#[test]
fn with_adjusting_off_a_release_captures_at_once() {
    let mut p = Picker::new([0.0, 0.0, 800.0, 600.0]);
    p.begin(Mode::Area, Vec::new());
    p.adjust = false;
    let mut rt = rune::Runtime::new(
        p,
        view,
        B,
        rune::Env {
            system_dark: true,
            scale: 2.0,
        },
    );
    rt.frame(0.0);
    drag(&mut rt, (100.0, 100.0), (300.0, 250.0));
    assert_eq!(
        (rt.state.sel, rt.state.adjusting),
        (None, false),
        "handed off on release"
    );
}

#[test]
fn a_scrolling_capture_starts_from_the_selection_and_shows_how_far_it_got() {
    let mut rt = waiting();
    rt.update(|p, _| p.mode = Mode::Scrolling);
    rt.frame(0.0);
    assert!(rt.find("adjust-capture").is_some(), "the selection waits to be started");
    rt.update(|p, _| p.confirm());
    rt.frame(0.0);
    assert_eq!(rt.state.scroll, Some(Scrolling::default()), "Return starts it");
    assert!(!rt.state.adjusting && rt.state.sel.is_some(), "the area stays marked");
    assert!(rt.find("handle-0").is_none(), "but can no longer be adjusted");
    for key in ["scroll-status", "scroll-cancel", "scroll-done"] {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is shown"));
        assert!(y > 350.0 && (0.0..=800.0).contains(&x), "{key} is below the area");
    }
    drag(&mut rt, (250.0, 200.0), (400.0, 300.0));
    assert_eq!(rt.state.sel, Some([200.0, 150.0, 300.0, 200.0]));
    rt.update(|p, _| {
        p.scroll = Some(Scrolling {
            height: 1240.0,
            lost: true,
            auto: true,
        })
    });
    rt.frame(0.0);
    assert!(
        rt.find("scroll-status").is_some() && rt.find("scroll-done").is_some(),
        "the bar stays while it reports"
    );
    let (x, y) = rt
        .find("scroll-auto")
        .expect("with the switch for scrolling automatically");
    assert!(y > 350.0 && (0.0..=800.0).contains(&x));
    rt.state.reset();
    assert_eq!(
        (rt.state.scroll, rt.state.sel),
        (None, None),
        "ending it clears the picker"
    );
}

#[test]
fn padding_grows_the_capture_and_stays_on_the_display() {
    let mut p = Picker::new([0.0, 0.0, 800.0, 600.0]);
    p.padding = 16.0;
    assert_eq!(p.padded([100.0, 100.0, 200.0, 100.0]), [84.0, 84.0, 232.0, 132.0]);
    assert_eq!(
        p.padded([4.0, 500.0, 200.0, 96.0]),
        [0.0, 484.0, 220.0, 116.0],
        "clipped at the display's edges"
    );
    p.padding = 0.0;
    assert_eq!(p.padded([100.0, 100.0, 200.0, 100.0]), [100.0, 100.0, 200.0, 100.0]);
}

#[test]
fn a_padded_selection_shows_its_margin_and_captured_size() {
    let mut rt = waiting();
    rt.state.padding = 8.0;
    rt.state.nudge([0.0, 0.0]);
    rt.pointer_move(700.0, 500.0);
    rt.frame(0.0);
    assert!(rt.find("padding").is_some(), "the dashed outline marks the padding");
    assert!(rt.find("adjust-padding").is_some(), "and the bar can change it");
    assert_eq!(
        rt.state.sel,
        Some([200.0, 150.0, 300.0, 200.0]),
        "the selection itself is unchanged"
    );
}

#[test]
fn handles_are_found_near_corners_then_edges() {
    let r = [100.0, 100.0, 200.0, 100.0];
    assert_eq!(
        handle_at(r, [102.0, 97.0]),
        Some(Edges {
            left: true,
            top: true,
            ..Edges::default()
        })
    );
    assert_eq!(
        handle_at(r, [200.0, 205.0]),
        Some(Edges {
            bottom: true,
            ..Edges::default()
        })
    );
    assert_eq!(handle_at(r, [200.0, 150.0]), None, "the middle is for moving");
    assert_eq!(handle_at(r, [400.0, 150.0]), None, "far outside");
    assert_eq!(
        handle_at([100.0, 100.0, 10.0, 100.0], [108.0, 150.0]),
        Some(Edges {
            right: true,
            ..Edges::default()
        })
    );
}

#[test]
fn a_drag_snaps_to_a_window_and_shows_which_edges_caught() {
    let mut p = Picker::new([0.0, 0.0, 800.0, 600.0]);
    p.begin(Mode::Area, vec![(1, [100.0, 100.0, 300.0, 200.0])]);
    let mut rt = rune::Runtime::new(
        p,
        view,
        B,
        rune::Env {
            system_dark: true,
            scale: 2.0,
        },
    );
    rt.frame(0.0);
    rt.pointer_down(104.0, 96.0);
    rt.pointer_move(250.0, 200.0);
    rt.pointer_move(395.0, 305.0);
    rt.frame(0.0);
    assert_eq!(rt.state.sel, Some([100.0, 100.0, 300.0, 200.0]), "exactly the window");
    for key in ["snap-left", "snap-right", "snap-top", "snap-bottom"] {
        assert!(rt.find(key).is_some(), "{key} is lit");
    }
    rt.pointer_up(395.0, 305.0);
    rt.frame(0.0);
}

#[test]
fn with_snapping_off_the_drag_is_exact() {
    let mut p = Picker::new([0.0, 0.0, 800.0, 600.0]);
    p.begin(Mode::Area, vec![(1, [100.0, 100.0, 300.0, 200.0])]);
    p.snap = false;
    let mut rt = rune::Runtime::new(
        p,
        view,
        B,
        rune::Env {
            system_dark: true,
            scale: 2.0,
        },
    );
    rt.frame(0.0);
    rt.pointer_down(104.0, 96.0);
    rt.pointer_move(395.0, 305.0);
    rt.frame(0.0);
    assert_eq!(rt.state.sel, Some([104.0, 96.0, 291.0, 209.0]));
    assert!(rt.find("snap-left").is_none());
}

#[test]
fn selection_maps_to_global_points() {
    let p = Picker::new([-1920.0, 120.0, 1920.0, 1080.0]);
    assert_eq!(p.global([100.0, 50.0, 300.0, 200.0]), [-1820.0, 170.0, 300.0, 200.0]);
}

#[test]
fn the_precision_aids_follow_the_pointer_when_turned_on() {
    let mut rt = runtime();
    rt.pointer_move(320.0, 240.0);
    rt.frame(0.0);
    assert!(
        rt.find("magnifier").is_none() && rt.find("cross-v").is_none(),
        "off by default"
    );
    rt.update(|p, _| {
        (p.magnifier, p.crosshair) = (true, true);
        p.still = Some(super::precision::demo_still(B, true));
    });
    rt.pointer_move(330.0, 250.0);
    rt.frame(0.0);
    assert!(
        rt.find("frozen").is_some(),
        "the frozen screen is drawn under the picker"
    );
    assert!(rt.find("cross-v").is_some() && rt.find("cross-h").is_some());
    let (x, y) = rt.find("magnifier").expect("the magnifier is shown");
    assert!(x > 330.0 && y > 250.0, "beside the pointer, not under it");
    rt.pointer_move(790.0, 590.0);
    rt.frame(0.0);
    let (x, y) = rt.find("magnifier").expect("still shown in the corner");
    assert!(x < 790.0 && y < 590.0, "flipped to stay on the display");
}

#[test]
fn the_lens_stays_on_the_display() {
    use super::precision::{LENS, lens_origin};
    assert_eq!(
        lens_origin([100.0, 100.0], B),
        [124.0, 152.0],
        "clear of the coordinates"
    );
    let [x, y] = lens_origin([790.0, 590.0], B);
    assert!(x + LENS <= 800.0 && y + LENS <= 600.0);
}

#[test]
fn a_locked_ratio_keeps_its_shape_in_any_direction_and_on_the_display() {
    let wide = Lock::Ratio(16.0, 9.0);
    assert_eq!(
        locked_rect((100.0, 100.0), (260.0, 120.0), B, wide),
        [100.0, 100.0, 160.0, 90.0]
    );
    assert_eq!(
        locked_rect((400.0, 400.0), (380.0, 220.0), B, wide),
        [80.0, 220.0, 320.0, 180.0]
    );
    assert_eq!(
        locked_rect((700.0, 100.0), (900.0, 110.0), B, wide),
        [700.0, 100.0, 100.0, 56.0],
        "stopped at the display's edge"
    );
    let square = Lock::Ratio(1.0, 1.0);
    let rect = resized_locked(
        [100.0, 100.0, 100.0, 100.0],
        Edges {
            right: true,
            ..Edges::default()
        },
        [250.0, 150.0],
        B,
        square,
    );
    assert_eq!(rect, [100.0, 100.0, 150.0, 150.0], "resizing keeps the ratio");
}

#[test]
fn a_fixed_size_is_placed_by_a_click_and_only_moves() {
    let mut p = Picker::new([0.0, 0.0, 800.0, 600.0]);
    p.begin(Mode::Region, Vec::new());
    p.lock = Lock::Size(200.0, 100.0);
    assert_eq!(
        locked_rect((700.0, 550.0), (701.0, 551.0), B, p.lock),
        [600.0, 500.0, 200.0, 100.0]
    );
    let mut rt = rune::Runtime::new(
        p,
        view,
        B,
        rune::Env {
            system_dark: true,
            scale: 2.0,
        },
    );
    rt.frame(0.0);
    drag(&mut rt, (100.0, 100.0), (102.0, 101.0));
    assert_eq!(rt.state.sel, Some([100.0, 100.0, 200.0, 100.0]));
    assert!(rt.find("handle-0").is_none(), "a fixed size has no handles");
    assert!(rt.find("adjust-lock").is_some(), "the bar shows the lock");
    drag(&mut rt, (300.0, 150.0), (350.0, 200.0));
    assert_eq!(
        rt.state.sel,
        Some([150.0, 150.0, 200.0, 100.0]),
        "its edge moves it instead"
    );
}

#[test]
fn locks_round_trip_through_their_ids_and_refit_the_selection() {
    for lock in [Lock::Free, Lock::Ratio(16.0, 9.0), Lock::Size(640.0, 400.0)] {
        assert_eq!(Lock::parse(&lock.id()), lock);
    }
    assert_eq!(Lock::parse("nonsense"), Lock::Free);
    let mut p = Picker::new([0.0, 0.0, 800.0, 600.0]);
    p.sel = Some([100.0, 100.0, 400.0, 100.0]);
    p.set_lock(Lock::Ratio(4.0, 3.0));
    assert_eq!(p.sel, Some([100.0, 100.0, 400.0, 300.0]));
}

#[test]
fn a_countdown_shows_the_seconds_left_and_lets_clicks_through() {
    let mut rt = runtime();
    rt.update(|p, _| p.countdown = Some(3));
    rt.frame(0.0);
    assert!(rt.find("countdown").is_some(), "the seconds left are shown");
    let (x, y) = rt.find("countdown-cancel").expect("with a way to cancel");
    assert!(y > 300.0 && (0.0..=800.0).contains(&x), "below the dial");
    drag(&mut rt, (100.0, 100.0), (300.0, 250.0));
    assert_eq!(rt.state.sel, None, "a drag doesn't start a selection");
    rt.state.reset();
    assert_eq!(rt.state.countdown, None, "ending it clears the countdown");
}

#[test]
fn picking_a_colour_never_leaves_a_selection_behind() {
    let mut p = Picker::new([0.0, 0.0, 800.0, 600.0]);
    p.begin(Mode::Colour, Vec::new());
    p.adjust = false;
    let mut rt = rune::Runtime::new(
        p,
        view,
        B,
        rune::Env {
            system_dark: true,
            scale: 2.0,
        },
    );
    rt.frame(0.0);
    rt.pointer_down(100.0, 100.0);
    rt.pointer_up(100.0, 100.0);
    rt.frame(0.0);
    assert_eq!(
        (rt.state.sel, rt.state.adjusting),
        (None, false),
        "a click picks one point"
    );
    drag(&mut rt, (100.0, 100.0), (300.0, 250.0));
    assert_eq!(
        (rt.state.sel, rt.state.adjusting),
        (None, false),
        "a drag picks an average"
    );
}

#[test]
fn the_ruler_measures_along_the_longer_axis_and_offers_a_stamp() {
    let mut p = Picker::new([0.0, 0.0, 800.0, 600.0]);
    p.begin(Mode::Ruler, Vec::new());
    let mut rt = rune::Runtime::new(
        p,
        view,
        B,
        rune::Env {
            system_dark: true,
            scale: 2.0,
        },
    );
    rt.frame(0.0);
    rt.pointer_down(100.0, 100.0);
    rt.pointer_move(200.0, 104.0);
    rt.pointer_move(300.0, 110.0);
    rt.frame(0.0);
    assert!(rt.find("ruler-readout").is_some(), "the length follows the pointer");
    rt.pointer_up(300.0, 110.0);
    rt.frame(0.0);
    let r = rt.state.ruler.expect("measured");
    assert_eq!((r.a, r.b, r.done), ([100.0, 100.0], [300.0, 100.0], true));
    assert_eq!(r.label(), "200 pt");
    for key in ["ruler-line", "ruler-length", "ruler-copy", "ruler-stamp"] {
        assert!(rt.find(key).is_some(), "{key} is shown");
    }
    assert_eq!(rt.state.sel, None, "no selection is made");
    drag(&mut rt, (400.0, 100.0), (410.0, 300.0));
    assert_eq!(
        rt.state.ruler.map(|r| r.b),
        Some([400.0, 300.0]),
        "a new measurement, vertical"
    );
}

#[test]
fn a_stamp_takes_the_measurement_with_room_around_it() {
    use super::ruler::Ruler;
    let r = Ruler {
        a: [10.0, 100.0],
        b: [210.0, 100.0],
        done: true,
    };
    let area = r.stamp_area(B);
    assert_eq!(area, [0.0, 68.0, 242.0, 64.0], "clipped at the display's edge");
    assert_eq!(r.within(area), [[10.0, 32.0], [210.0, 32.0]]);
}
