use crate::capture::shot::Shot;

const COLS: usize = 64;
const SAMPLES: usize = 8;
const CELL_TOL: u8 = 2;
const MIN_BAND: usize = 12;
const EDGE_POINTS: f32 = 16.0;
const MAX_PIXELS: usize = 150_000_000;
const MAX_ROWS: usize = 60_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Same,
    Moved,
    Grew,
    Lost,
    Full,
}

pub struct Stitcher {
    width: usize,
    height: usize,
    scale: f32,
    canvas: Vec<u8>,
    pos: usize,
    cols: usize,
    sigs: Vec<u8>,
    max_rows: usize,
    full: bool,
}

impl Stitcher {
    pub fn new(first: &Shot) -> Stitcher {
        let (width, height) = (first.width as usize, first.height as usize);
        let cols = COLS.min(width).max(1);
        Stitcher {
            width,
            height,
            scale: first.scale,
            canvas: first.rgba.to_vec(),
            pos: 0,
            cols,
            sigs: signatures(first, cols),
            max_rows: MAX_ROWS.min(MAX_PIXELS / width.max(1)).max(height),
            full: false,
        }
    }

    pub fn rows(&self) -> usize {
        self.canvas.len() / (self.width * 4)
    }

    pub fn point_height(&self) -> f32 {
        self.rows() as f32 / self.scale
    }

    pub fn finish(self) -> Shot {
        let rows = self.rows();
        Shot {
            opaque: true,
            ..Shot::new(self.width as u32, rows as u32, self.canvas, self.scale)
        }
    }

    pub fn push(&mut self, frame: &Shot) -> Step {
        if self.full {
            return Step::Full;
        }
        if (frame.width as usize, frame.height as usize) != (self.width, self.height) {
            return Step::Lost;
        }
        let sigs = signatures(frame, self.cols);
        let Some(change) = Change::between(&self.sigs, &sigs, self.cols) else {
            return Step::Same;
        };
        if change.len() < MIN_BAND {
            return Step::Same;
        }
        let Some(shift) = change.shift(&self.sigs, &sigs, self.cols) else {
            return Step::Lost;
        };
        let step = self.place(frame, &change, shift);
        self.sigs = sigs;
        step
    }

    fn place(&mut self, frame: &Shot, change: &Change, shift: isize) -> Step {
        let stride = self.width * 4;
        let rows = self.rows();
        let (top, bottom) = (change.top, self.height - change.end);
        let clear = ((EDGE_POINTS * self.scale).round() as usize).min(change.least());
        let redrawn = |new: usize| (change.len() / 2).min(change.len().saturating_sub(new + clear));
        let at = self.pos as isize + shift;
        if at < 0 {
            let room = self.max_rows - rows;
            let new = (-at) as usize;
            let take = new.min(room);
            let from = top + new - take;
            let edge = redrawn(new);
            self.canvas.splice(
                top * stride..(top + edge) * stride,
                frame.rgba[from * stride..(top + new + edge) * stride].iter().copied(),
            );
            self.pos = 0;
            self.full = take < new;
            return if self.full { Step::Full } else { Step::Grew };
        }
        let at = at as usize;
        self.pos = at;
        let end = at + self.height;
        if end <= rows {
            return Step::Moved;
        }
        let new = end - rows;
        let edge = redrawn(new);
        let take = new.min(self.max_rows - rows);
        self.canvas.truncate((rows - bottom - edge) * stride);
        let from = self.height - bottom - new - edge;
        self.canvas
            .extend_from_slice(&frame.rgba[from * stride..(from + edge + take) * stride]);
        self.canvas
            .extend_from_slice(&frame.rgba[(self.height - bottom) * stride..]);
        self.full = take < new;
        if self.full { Step::Full } else { Step::Grew }
    }
}

fn signatures(shot: &Shot, cols: usize) -> Vec<u8> {
    let (w, h) = (shot.width as usize, shot.height as usize);
    let offsets: Vec<usize> = (0..cols)
        .flat_map(|c| {
            let (x0, x1) = (c * w / cols, ((c + 1) * w / cols).max(c * w / cols + 1));
            (0..SAMPLES).map(move |k| (x0 + k * (x1 - x0) / SAMPLES).min(w - 1) * 4)
        })
        .collect();
    let mut out = Vec::with_capacity(cols * h);
    for row in shot.rgba.chunks_exact(w * 4) {
        for cell in offsets.as_chunks::<SAMPLES>().0 {
            let sum: u32 = cell
                .iter()
                .map(|&at| 77 * row[at] as u32 + 150 * row[at + 1] as u32 + 29 * row[at + 2] as u32)
                .sum();
            out.push((sum / (256 * SAMPLES as u32)) as u8);
        }
    }
    out
}

struct Change {
    top: usize,
    end: usize,
    mask: Vec<u8>,
    active: u32,
}

impl Change {
    fn between(old: &[u8], new: &[u8], cols: usize) -> Option<Change> {
        let mut mask = vec![0u8; cols];
        let (mut top, mut end) = (usize::MAX, 0);
        for (y, (a, b)) in old.chunks_exact(cols).zip(new.chunks_exact(cols)).enumerate() {
            let mut changed = false;
            for ((a, b), m) in a.iter().zip(b).zip(&mut mask) {
                if a.abs_diff(*b) > CELL_TOL {
                    *m = 0xFF;
                    changed = true;
                }
            }
            if changed {
                top = top.min(y);
                end = y + 1;
            }
        }
        let active = mask.iter().filter(|m| **m != 0).count() as u32;
        (end > 0).then_some(Change { top, end, mask, active })
    }

    fn len(&self) -> usize {
        self.end - self.top
    }

    fn least(&self) -> usize {
        (self.len() / 10).max(MIN_BAND)
    }

    fn distance(&self, a: &[u8], b: &[u8]) -> u32 {
        a.iter()
            .zip(b)
            .zip(&self.mask)
            .map(|((a, b), m)| (a.abs_diff(*b) & m) as u32)
            .sum()
    }

    fn shift(&self, old: &[u8], new: &[u8], cols: usize) -> Option<isize> {
        let len = self.len();
        let row = |i: usize| (self.top + i) * cols..(self.top + i + 1) * cols;
        let near = self.active * CELL_TOL as u32;
        let mut carrying = Vec::with_capacity(len + 1);
        carrying.push(0u32);
        for i in 0..len {
            let carries = i > 0 && self.distance(&old[row(i)], &old[row(i - 1)]) > self.active;
            carrying.push(carrying[i] + carries as u32);
        }
        let least = self.least();
        let mut best: Option<(isize, u32, u32)> = None;
        for by in 1..=len.saturating_sub(least) {
            for up in [true, false] {
                let info = if up {
                    carrying[len] - carrying[by]
                } else {
                    carrying[len - by]
                };
                if info < 2 {
                    continue;
                }
                let allowed = info / 8;
                let mut missed = 0;
                for i in 0..len - by {
                    let (o, n) = if up { (i + by, i) } else { (i, i + by) };
                    if self.distance(&old[row(o)], &new[row(n)]) > near {
                        missed += 1;
                        if missed > allowed {
                            break;
                        }
                    }
                }
                if missed > allowed {
                    continue;
                }
                let shift = if up { by as isize } else { -(by as isize) };
                if missed == 0 {
                    return Some(shift);
                }
                if best.is_none_or(|(_, m, i)| (missed as u64) * (i as u64) < (m as u64) * (info as u64)) {
                    best = Some((shift, missed, info));
                }
            }
        }
        best.map(|(shift, ..)| shift)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 240;

    fn page(rows: usize) -> Vec<u8> {
        let mut px = Vec::with_capacity(rows * W * 4);
        for y in 0..rows as u32 {
            for x in 0..W as u32 {
                let n = (x.wrapping_mul(2_654_435_761) ^ y.wrapping_mul(40_503)).wrapping_mul(2_246_822_519) >> 8;
                px.extend_from_slice(&[n as u8, (n >> 8) as u8, (n >> 16) as u8, 255]);
            }
        }
        px
    }

    fn view(page: &[u8], at: usize) -> Shot {
        Shot::new(W as u32, 200, page[at * W * 4..(at + 200) * W * 4].to_vec(), 2.0)
    }

    fn framed(page: &[u8], at: usize, head: usize, foot: usize) -> Shot {
        let mut shot = view(page, at).rgba.to_vec();
        shot[..head * W * 4].fill(40);
        let len = shot.len();
        shot[len - foot * W * 4..].fill(90);
        Shot::new(W as u32, 200, shot, 2.0)
    }

    #[test]
    fn scrolling_down_joins_the_frames_into_the_page() {
        let page = page(1000);
        let mut s = Stitcher::new(&view(&page, 0));
        for at in [30, 31, 95, 240, 400, 560, 700, 800] {
            assert_eq!(s.push(&view(&page, at)), Step::Grew, "at {at}");
            assert_eq!(s.push(&view(&page, at)), Step::Same, "the same frame again, at {at}");
        }
        assert_eq!(s.rows(), 1000);
        let shot = s.finish();
        assert_eq!(
            (shot.width, shot.height, shot.scale, shot.opaque),
            (W as u32, 1000, 2.0, true)
        );
        assert!(shot.rgba[..] == page[..], "the capture is the page, pixel for pixel");
    }

    #[test]
    fn a_frame_that_shows_nothing_new_adds_nothing() {
        let page = page(600);
        let mut s = Stitcher::new(&view(&page, 100));
        assert_eq!(s.push(&view(&page, 100)), Step::Same);
        assert_eq!(s.push(&view(&page, 180)), Step::Grew);
        assert_eq!(s.push(&view(&page, 120)), Step::Moved, "back over rows it has");
        assert_eq!(s.push(&view(&page, 180)), Step::Moved);
        assert_eq!(s.rows(), 280);
        assert!(s.finish().rgba[..] == page[100 * W * 4..380 * W * 4]);
    }

    #[test]
    fn scrolling_up_adds_rows_above() {
        let page = page(700);
        let mut s = Stitcher::new(&view(&page, 300));
        assert_eq!(s.push(&view(&page, 360)), Step::Grew);
        assert_eq!(
            s.push(&view(&page, 250)),
            Step::Grew,
            "past the start: rows go in above"
        );
        assert_eq!(s.push(&view(&page, 120)), Step::Grew);
        assert_eq!(s.push(&view(&page, 400)), Step::Lost, "further than the frames overlap");
        assert_eq!(
            s.push(&view(&page, 200)),
            Step::Moved,
            "and picked up again on the way back"
        );
        assert_eq!(s.rows(), 440);
        assert!(s.finish().rgba[..] == page[120 * W * 4..560 * W * 4]);
    }

    #[test]
    fn bars_stuck_to_the_top_and_bottom_are_kept_once() {
        let page = page(900);
        let mut s = Stitcher::new(&framed(&page, 0, 24, 16));
        for at in [50, 130, 131, 260, 400] {
            assert_eq!(s.push(&framed(&page, at, 24, 16)), Step::Grew, "at {at}");
        }
        assert_eq!(s.rows(), 600);
        let shot = s.finish();
        let row = |y: usize| &shot.rgba[y * W * 4..(y + 1) * W * 4];
        assert!(
            (0..24).all(|y| row(y).iter().all(|&b| b == 40)),
            "the header is at the top"
        );
        assert!(
            (584..600).all(|y| row(y).iter().all(|&b| b == 90)),
            "the footer is at the bottom"
        );
        assert!(
            shot.rgba[24 * W * 4..584 * W * 4] == page[24 * W * 4..584 * W * 4],
            "and the page runs unbroken between them"
        );
    }

    #[test]
    fn what_is_drawn_over_a_frames_edges_does_not_stripe_the_capture() {
        let page = page(900);
        let bordered = |at: usize| {
            let mut px = view(&page, at).rgba.to_vec();
            let len = px.len();
            for at in (0..W * 4).chain(len - W * 4..len) {
                px[at] = px[at].saturating_add(60);
            }
            Shot::new(W as u32, 200, px, 2.0)
        };
        let mut s = Stitcher::new(&bordered(300));
        for at in [302, 303, 310, 400, 401, 520, 500, 380, 298, 297, 290, 200, 199, 120] {
            assert_ne!(s.push(&bordered(at)), Step::Lost, "at {at}");
        }
        assert_eq!(s.rows(), 600);
        let shot = s.finish();
        assert!(
            shot.rgba[W * 4..599 * W * 4] == page[121 * W * 4..719 * W * 4],
            "only the image's own edges show the border"
        );
    }

    #[test]
    fn what_floats_in_a_corner_for_a_while_leaves_no_mark() {
        let page = page(900);
        let boxed = |at: usize, shown: bool| {
            let mut px = view(&page, at).rgba.to_vec();
            for y in (187..195).filter(|_| shown) {
                px[y * W * 4..(y * W + 90) * 4].fill(10);
            }
            Shot::new(W as u32, 200, px, 2.0)
        };
        let mut s = Stitcher::new(&boxed(0, false));
        for (at, shown) in [
            (20, false),
            (40, true),
            (60, true),
            (80, true),
            (100, true),
            (120, false),
            (140, false),
            (200, false),
            (260, false),
        ] {
            assert_eq!(s.push(&boxed(at, shown)), Step::Grew, "at {at}");
        }
        assert!(s.finish().rgba[..] == page[..460 * W * 4], "the page, without the box");
    }

    #[test]
    fn a_column_that_stands_still_does_not_stop_the_rest_being_followed() {
        let page = page(600);
        let with_sidebar = |at: usize| {
            let mut px = view(&page, at).rgba.to_vec();
            for (y, row) in px.as_chunks_mut::<{ W * 4 }>().0.iter_mut().enumerate() {
                for (x, p) in row.as_chunks_mut::<4>().0.iter_mut().take(W / 3).enumerate() {
                    p.copy_from_slice(&[(x * 7 + y * 3) as u8, (y * 11) as u8, 60, 255]);
                }
            }
            Shot::new(W as u32, 200, px, 2.0)
        };
        let mut s = Stitcher::new(&with_sidebar(0));
        assert_eq!(s.push(&with_sidebar(70)), Step::Grew);
        assert_eq!(s.push(&with_sidebar(190)), Step::Grew);
        assert_eq!(s.rows(), 390);
        let shot = s.finish();
        let right = |px: &[u8], y: usize| px[(y * W + W / 2) * 4..(y + 1) * W * 4].to_vec();
        assert!(
            (0..390).all(|y| right(&shot.rgba, y) == right(&page, y)),
            "the scrolling part is the page"
        );
    }

    #[test]
    fn small_changes_in_place_are_not_scrolling() {
        let page = page(600);
        let mut s = Stitcher::new(&view(&page, 0));
        let mut blink = view(&page, 0).rgba.to_vec();
        for y in 80..88 {
            blink[(y * W + 50) * 4..(y * W + 58) * 4].fill(0);
        }
        assert_eq!(s.push(&Shot::new(W as u32, 200, blink, 2.0)), Step::Same);
        let mut lit = view(&page, 60).rgba.to_vec();
        for b in &mut lit[100 * W * 4..110 * W * 4] {
            *b = b.saturating_add(40);
        }
        assert_eq!(s.push(&Shot::new(W as u32, 200, lit, 2.0)), Step::Grew);
        assert_eq!(s.rows(), 260);
    }

    #[test]
    fn blank_rows_say_nothing_about_how_far_it_scrolled() {
        let mut page = vec![255u8; 800 * W * 4];
        for line in (0..800).step_by(20).filter(|l| !(300..400).contains(l)) {
            for y in line..line + 6 {
                let ink = |x: &usize| {
                    ((*x as u32).wrapping_mul(2_654_435_761) ^ ((line + y) as u32).wrapping_mul(40_503))
                        .wrapping_mul(2_246_822_519)
                        >> 20
                        & 3
                        < 2
                };
                for x in (0..W).filter(ink) {
                    page[(y * W + x) * 4..(y * W + x) * 4 + 3].fill(20);
                }
            }
        }
        let mut s = Stitcher::new(&view(&page, 0));
        for at in [60, 120, 180, 240, 300, 360, 420, 480, 540, 600] {
            assert_ne!(s.push(&view(&page, at)), Step::Lost, "at {at}");
        }
        assert_eq!(s.rows(), 800);
        assert!(s.finish().rgba[..] == page[..]);
    }

    #[test]
    fn a_frame_of_another_size_is_skipped() {
        let page = page(400);
        let mut s = Stitcher::new(&view(&page, 0));
        assert_eq!(s.push(&Shot::new(100, 100, vec![0; 100 * 100 * 4], 2.0)), Step::Lost);
        assert_eq!(s.rows(), 200);
    }

    #[test]
    fn it_stops_growing_at_its_limit() {
        let page = page(1000);
        let mut s = Stitcher::new(&view(&page, 0));
        s.max_rows = 330;
        assert_eq!(s.push(&view(&page, 100)), Step::Grew);
        assert_eq!(s.push(&view(&page, 200)), Step::Full);
        assert_eq!(s.rows(), 330);
        assert!(
            s.finish().rgba[..] == page[..330 * W * 4],
            "what it has is still the page"
        );
        let mut s = Stitcher::new(&view(&page, 500));
        s.max_rows = 260;
        assert_eq!(s.push(&view(&page, 400)), Step::Full);
        assert!(s.finish().rgba[..] == page[440 * W * 4..700 * W * 4]);
    }
}
