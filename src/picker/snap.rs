use crate::capture::shot::{Shot, luma};

pub const RADIUS: f32 = 8.0;

const LINE_REACH: f32 = 10.0;
const LINE_COVERAGE: f32 = 0.75;
const MIN_STEP: f32 = 2.0;
const SHARPNESS: f32 = 3.0;
const SURROUND: usize = 4;
const EVEN_SHARE: f32 = 0.7;
const EVEN_TOLERANCE: i32 = 3;

const ALIGN_REACH: f32 = 30.0;
const INK: i32 = 24;
const GUTTER: f32 = 3.0;
const ALIGNED_LINES: usize = 2;

pub struct EdgeMap {
    w: usize,
    h: usize,
    scale: f32,
    luma: Vec<u8>,
}

impl EdgeMap {
    pub fn from_shot(shot: &Shot) -> EdgeMap {
        let luma = shot
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|px| luma(px[0], px[1], px[2]))
            .collect();
        EdgeMap {
            w: shot.width as usize,
            h: shot.height as usize,
            scale: shot.scale.max(1.0),
            luma,
        }
    }

    pub fn from_luma(w: usize, h: usize, scale: f32, luma: Vec<u8>) -> EdgeMap {
        debug_assert_eq!(luma.len(), w * h);
        EdgeMap {
            w,
            h,
            scale: scale.max(1.0),
            luma,
        }
    }

    fn edges(&self, vertical: bool, across: f32, along: f32) -> Vec<f32> {
        let (n_across, n_along) = if vertical { (self.w, self.h) } else { (self.h, self.w) };
        let get = |c: usize, r: usize| -> i32 {
            if vertical {
                self.luma[r * self.w + c] as i32
            } else {
                self.luma[c * self.w + r] as i32
            }
        };
        let s = self.scale;
        let reach = (LINE_REACH * s) as usize;
        let at_along = ((along * s) as usize).min(n_along.saturating_sub(1));
        let (lo, hi) = (
            at_along.saturating_sub(reach),
            (at_along + reach).min(n_along.saturating_sub(1)),
        );
        let first = ((across - RADIUS) * s).max(1.0) as usize;
        let last = (((across + RADIUS) * s) as usize).min(n_across.saturating_sub(1));
        if first > last || lo > hi {
            return Vec::new();
        }
        let (from, to) = (
            first.saturating_sub(SURROUND).max(1),
            (last + SURROUND).min(n_across.saturating_sub(1)),
        );
        let steps: Vec<(f32, f32)> = (from..=to)
            .map(|c| {
                let diffs = (lo..=hi).map(|r| (get(c - 1, r) - get(c, r)) as f32);
                let n = (hi - lo + 1) as f32;
                let mean = diffs.clone().sum::<f32>() / n;
                let agree = diffs
                    .filter(|d| d.abs() >= MIN_STEP && d.signum() == mean.signum())
                    .count() as f32
                    / n;
                (mean.abs(), agree)
            })
            .collect();
        let mut out = Vec::new();
        for c in first..=last {
            let i = c - from;
            let (strength, agree) = steps[i];
            if strength < MIN_STEP || agree < LINE_COVERAGE {
                continue;
            }
            let mut around: Vec<f32> = (i.saturating_sub(SURROUND)..=(i + SURROUND).min(steps.len() - 1))
                .filter(|&j| j + 1 < i || j > i + 1)
                .map(|j| steps[j].0)
                .collect();
            around.sort_by(f32::total_cmp);
            let median = around.get(around.len() / 2).copied().unwrap_or(0.0);
            let even = |side: usize| {
                let mut v: Vec<i32> = (lo..=hi).map(|r| get(side, r)).collect();
                v.sort_unstable();
                let typical = v[v.len() / 2];
                v.iter().filter(|x| (**x - typical).abs() <= EVEN_TOLERANCE).count() as f32
                    >= v.len() as f32 * EVEN_SHARE
            };
            if strength >= SHARPNESS * median && even(c - 1) && even(c) {
                out.push(c as f32 / s);
            }
        }
        out
    }

    fn alignments(&self, x: f32, y: f32) -> Vec<f32> {
        let s = self.scale;
        let reach = (ALIGN_REACH * s) as usize;
        let gutter = ((GUTTER * s).round() as usize).max(1);
        let at = ((y * s) as usize).min(self.h.saturating_sub(1));
        let (lo, hi) = (at.saturating_sub(reach), (at + reach).min(self.h.saturating_sub(1)));
        let first = (((x - RADIUS) * s).max(0.0) as usize).max(gutter + 1);
        let last = (((x + RADIUS) * s) as usize).min(self.w.saturating_sub(gutter + 1));
        if first > last {
            return Vec::new();
        }
        let (from, to) = (first - gutter - 1, last + gutter);
        let ink: Vec<Vec<bool>> = (lo..=hi)
            .map(|r| {
                let row = &self.luma[r * self.w..(r + 1) * self.w];
                let mut v: Vec<u8> = row[from..=to].to_vec();
                v.sort_unstable();
                let bg = v[v.len() / 2] as i32;
                row[from..=to].iter().map(|&l| (l as i32 - bg).abs() >= INK).collect()
            })
            .collect();
        let col = |c: usize| c - from;
        let give = (s.round() as usize).max(1);
        let lines_in = |cols: std::ops::Range<usize>| {
            let mut runs = 0;
            let mut was = false;
            for row in &ink {
                let now = cols.clone().any(|c| row[col(c)]);
                if now && !was {
                    runs += 1;
                }
                was = now;
            }
            runs
        };
        let empty = |cols: std::ops::Range<usize>| ink.iter().all(|row| cols.clone().all(|c| !row[col(c)]));
        let mut out = Vec::new();
        for c in first..=last {
            let ends = lines_in(c.saturating_sub(give).max(from)..c) >= ALIGNED_LINES && empty(c..c + gutter);
            let starts = lines_in(c..(c + give).min(to + 1)) >= ALIGNED_LINES && empty(c - gutter..c);
            if ends || starts {
                out.push(c as f32 / s);
            }
        }
        out
    }
}

pub struct Snapper<'a> {
    pub display: (f32, f32),
    pub windows: &'a [[f32; 4]],
    pub edges: Option<&'a EdgeMap>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Snapped {
    pub x: bool,
    pub y: bool,
}

impl Snapper<'_> {
    fn hidden(&self, i: usize, p: [f32; 2]) -> bool {
        self.windows[..i]
            .iter()
            .any(|r| p[0] > r[0] + 0.5 && p[0] < r[0] + r[2] - 0.5 && p[1] > r[1] + 0.5 && p[1] < r[1] + r[3] - 0.5)
    }

    fn nearest(at: f32, candidates: impl Iterator<Item = f32>) -> Option<f32> {
        candidates
            .filter(|c| (c - at).abs() <= RADIUS)
            .min_by(|a, b| (a - at).abs().total_cmp(&(b - at).abs()))
    }

    fn snap_x(&self, [x, y]: [f32; 2]) -> Option<f32> {
        let display = [0.0, self.display.0].into_iter();
        let windows = self.windows.iter().enumerate().flat_map(move |(i, r)| {
            let within = y >= r[1] - RADIUS && y <= r[1] + r[3] + RADIUS;
            let along = y.clamp(r[1], r[1] + r[3]);
            [r[0], r[0] + r[2]]
                .into_iter()
                .filter(move |&edge| within && !self.hidden(i, [edge, along]))
        });
        let lines = self
            .edges
            .into_iter()
            .flat_map(move |map| map.edges(true, x, y).into_iter().chain(map.alignments(x, y)));
        Self::nearest(x, display.chain(windows).chain(lines))
    }

    fn snap_y(&self, [x, y]: [f32; 2]) -> Option<f32> {
        let display = [0.0, self.display.1].into_iter();
        let windows = self.windows.iter().enumerate().flat_map(move |(i, r)| {
            let within = x >= r[0] - RADIUS && x <= r[0] + r[2] + RADIUS;
            let along = x.clamp(r[0], r[0] + r[2]);
            [r[1], r[1] + r[3]]
                .into_iter()
                .filter(move |&edge| within && !self.hidden(i, [along, edge]))
        });
        let lines = self.edges.into_iter().flat_map(move |map| map.edges(false, y, x));
        Self::nearest(y, display.chain(windows).chain(lines))
    }

    pub fn snap(&self, p: [f32; 2]) -> ([f32; 2], Snapped) {
        self.snap_along(p, &[p[1]], &[p[0]])
    }

    pub fn snap_along(&self, p: [f32; 2], ys: &[f32], xs: &[f32]) -> ([f32; 2], Snapped) {
        let x = Self::nearest(p[0], ys.iter().filter_map(|&y| self.snap_x([p[0], y])));
        let y = Self::nearest(p[1], xs.iter().filter_map(|&x| self.snap_y([x, p[1]])));
        (
            [x.unwrap_or(p[0]), y.unwrap_or(p[1])],
            Snapped {
                x: x.is_some(),
                y: y.is_some(),
            },
        )
    }
}

pub fn along_edge(corner: f32, far: f32) -> [f32; 3] {
    let half = (far - corner) / 2.0;
    let inset = half.abs().min(LINE_REACH + RADIUS).copysign(half);
    [corner, corner + inset, corner + half]
}

#[cfg(test)]
mod tests {
    use super::*;

    const DISPLAY: (f32, f32) = (800.0, 600.0);

    fn snapper(windows: &[[f32; 4]]) -> Snapper<'_> {
        Snapper {
            display: DISPLAY,
            windows,
            edges: None,
        }
    }

    #[test]
    fn a_point_near_a_window_edge_lands_on_it() {
        let w = [[100.0, 100.0, 300.0, 200.0]];
        let (p, s) = snapper(&w).snap([105.0, 150.0]);
        assert_eq!((p, s), ([100.0, 150.0], Snapped { x: true, y: false }));
        let (p, s) = snapper(&w).snap([396.0, 297.0]);
        assert_eq!(
            (p, s),
            ([400.0, 300.0], Snapped { x: true, y: true }),
            "the bottom-right corner"
        );
    }

    #[test]
    fn far_from_every_edge_nothing_moves() {
        let w = [[100.0, 100.0, 300.0, 200.0]];
        assert_eq!(snapper(&w).snap([250.0, 200.0]), ([250.0, 200.0], Snapped::default()));
    }

    #[test]
    fn display_edges_snap_too() {
        assert_eq!(snapper(&[]).snap([4.0, 595.0]).0, [0.0, 600.0]);
    }

    #[test]
    fn an_edge_only_snaps_beside_its_window() {
        let w = [[100.0, 100.0, 300.0, 200.0]];
        assert_eq!(snapper(&w).snap([103.0, 450.0]).1, Snapped::default());
    }

    #[test]
    fn an_edge_hidden_behind_a_window_in_front_does_not_snap() {
        let w = [[150.0, 120.0, 300.0, 300.0], [200.0, 100.0, 400.0, 400.0]];
        let (p, s) = snapper(&w).snap([203.0, 200.0]);
        assert_eq!((p, s.x), ([203.0, 200.0], false), "hidden: {p:?}");
        let (p, _) = snapper(&w).snap([203.0, 460.0]);
        assert_eq!(p[0], 200.0, "below the front window the same edge is visible again");
    }

    #[test]
    fn the_nearest_edge_wins() {
        let w = [[106.0, 100.0, 200.0, 200.0], [100.0, 100.0, 300.0, 200.0]];
        assert_eq!(snapper(&w).snap([104.0, 150.0]).0[0], 106.0);
    }

    #[test]
    fn a_press_just_outside_a_corner_catches_both_edges() {
        let w = [[100.0, 100.0, 300.0, 200.0]];
        assert_eq!(
            snapper(&w).snap([96.0, 95.0]),
            ([100.0, 100.0], Snapped { x: true, y: true })
        );
    }

    fn screen(w: u32, h: u32, line_x: u32, top: u32, bottom: u32, line_y: u32) -> Shot {
        let (pw, ph) = (w * 2, h * 2);
        let mut px = vec![255u8; (pw * ph * 4) as usize];
        for y in 0..ph {
            for x in 0..pw {
                let on_v = x == line_x * 2 && y >= top * 2 && y < bottom * 2;
                let on_h = y == line_y * 2;
                if on_v || on_h {
                    let o = ((y * pw + x) * 4) as usize;
                    px[o..o + 3].copy_from_slice(&[150, 150, 150]);
                }
            }
        }
        Shot::new(pw, ph, px, 2.0)
    }

    #[test]
    fn hairlines_on_screen_snap() {
        let map = EdgeMap::from_shot(&screen(200, 150, 60, 0, 150, 90));
        let s = Snapper {
            display: (200.0, 150.0),
            windows: &[],
            edges: Some(&map),
        };
        let (p, snapped) = s.snap([64.0, 40.0]);
        assert!(snapped.x && (p[0] - 60.0).abs() <= 1.0, "onto the vertical line: {p:?}");
        let (p, snapped) = s.snap([120.0, 86.0]);
        assert!(
            snapped.y && (p[1] - 90.0).abs() <= 1.0,
            "onto the horizontal line: {p:?}"
        );
    }

    fn panel(w: usize, h: usize, left: usize, top: usize) -> EdgeMap {
        let luma = (0..w * h)
            .map(|i| if i % w >= left && i / w >= top { 100 } else { 255 })
            .collect();
        EdgeMap::from_luma(w, h, 1.0, luma)
    }

    #[test]
    fn a_corner_snaps_to_both_edges_of_a_panels_corner() {
        let map = panel(300, 200, 60, 90);
        let s = Snapper {
            display: (300.0, 200.0),
            windows: &[],
            edges: Some(&map),
        };
        for at in [[63.0, 93.0], [56.0, 86.0], [64.0, 85.0], [55.0, 95.0]] {
            let point = s.snap(at).1;
            assert!(
                !(point.x && point.y),
                "at {at:?} the lines end, so a point alone can't catch both"
            );
            let got = s.snap_along(at, &along_edge(at[1], 180.0), &along_edge(at[0], 260.0));
            assert_eq!(got, ([60.0, 90.0], Snapped { x: true, y: true }), "from {at:?}");
        }
    }

    #[test]
    fn along_edge_stays_within_a_short_side() {
        assert_eq!(along_edge(100.0, 300.0), [100.0, 118.0, 200.0]);
        assert_eq!(along_edge(300.0, 100.0), [300.0, 282.0, 200.0]);
        assert_eq!(along_edge(100.0, 110.0), [100.0, 105.0, 105.0]);
    }

    #[test]
    fn short_strokes_like_letters_do_not_snap() {
        let map = EdgeMap::from_shot(&screen(200, 150, 60, 36, 44, 1000));
        let s = Snapper {
            display: (200.0, 150.0),
            windows: &[],
            edges: Some(&map),
        };
        assert!(!s.snap([63.0, 40.0]).1.x);
    }

    fn table(w: u32, h: u32) -> Shot {
        let (pw, ph) = (w * 2, h * 2);
        let mut px = vec![255u8; (pw * ph * 4) as usize];
        for y in 0..ph {
            let row = y / 48;
            let shade = if row % 2 == 0 { 30 } else { 35 };
            for x in 0..pw {
                let in_text = (y % 48) >= 16 && (y % 48) < 32 && x % 14 < 8 && x > 40 && x < pw - 40;
                let v = if in_text { 220 } else { shade };
                let o = ((y * pw + x) * 4) as usize;
                px[o..o + 3].copy_from_slice(&[v, v, v]);
            }
        }
        Shot::new(pw, ph, px, 2.0)
    }

    #[test]
    fn faint_table_rows_snap() {
        let map = EdgeMap::from_shot(&table(300, 200));
        let s = Snapper {
            display: (300.0, 200.0),
            windows: &[],
            edges: Some(&map),
        };
        for at in [[150.0, 45.0], [10.0, 51.0], [150.0, 70.0]] {
            let (p, snapped) = s.snap(at);
            let want = (at[1] / 24.0).round() * 24.0;
            assert!(
                snapped.y && (p[1] - want).abs() < 0.01,
                "{at:?} snaps to the row edge at {want}: {p:?}"
            );
        }
    }

    #[test]
    fn the_baseline_of_a_line_of_text_does_not_snap() {
        let (pw, ph) = (400u32, 200u32);
        let mut px = vec![30u8; (pw * ph * 4) as usize];
        for y in 60..80u32 {
            for x in 0..pw {
                let in_glyph = (x * 7 + (x / 5) * 3) % 9 < 5;
                if in_glyph {
                    let o = ((y * pw + x) * 4) as usize;
                    px[o..o + 3].copy_from_slice(&[230, 230, 230]);
                }
            }
        }
        let map = EdgeMap::from_shot(&Shot::new(pw, ph, px, 2.0));
        let s = Snapper {
            display: (200.0, 100.0),
            windows: &[],
            edges: Some(&map),
        };
        assert!(!s.snap([100.0, 37.0]).1.y, "the top of the text isn't an edge");
        assert!(!s.snap([100.0, 42.0]).1.y, "nor is its baseline");
    }

    fn list(w: u32, h: u32) -> Shot {
        let (pw, ph) = (w * 2, h * 2);
        let mut px = vec![0u8; (pw * ph * 4) as usize];
        for y in 0..ph {
            let row = (y / 48) as usize;
            let shade = if row.is_multiple_of(2) { 30 } else { 35 };
            let in_line = (y % 48) >= 16 && (y % 48) < 34;
            let (name_end, num_start) = (80 + 20 * (row as u32 % 4) * 2, 400 - 30 - 12 * (row as u32 % 3) * 2);
            for x in 0..pw {
                let glyph = |from: u32, to: u32| {
                    x >= from && x < to && (x - from + row as u32) % 4 < 2 || (x + 1 == to && x >= from)
                };
                let ink = in_line && (glyph(80, name_end + 80) || glyph(num_start, 400));
                let v = if ink { 220 } else { shade };
                let o = ((y * pw + x) * 4) as usize;
                px[o..o + 4].copy_from_slice(&[v, v, v, 255]);
            }
        }
        Shot::new(pw, ph, px, 2.0)
    }

    #[test]
    fn the_edges_of_aligned_columns_snap() {
        let map = EdgeMap::from_shot(&list(260, 200));
        let s = Snapper {
            display: (260.0, 200.0),
            windows: &[],
            edges: Some(&map),
        };
        for y in [30.0, 75.0, 140.0] {
            let (p, snapped) = s.snap([44.0, y]);
            assert!(
                snapped.x && (p[0] - 40.0).abs() < 0.01,
                "the names start at 40, near y {y}: {p:?}"
            );
            let (p, snapped) = s.snap([195.0, y]);
            assert!(
                snapped.x && (p[0] - 200.0).abs() < 0.01,
                "the numbers end at 200, near y {y}: {p:?}"
            );
        }
    }

    #[test]
    fn the_gaps_inside_ragged_text_do_not_snap() {
        let map = EdgeMap::from_shot(&list(260, 200));
        let s = Snapper {
            display: (260.0, 200.0),
            windows: &[],
            edges: Some(&map),
        };
        for x in [70.0, 100.0, 160.0] {
            assert!(!s.snap([x, 75.0]).1.x, "nothing lines up at {x}");
        }
    }

    #[test]
    fn a_smooth_gradient_does_not_snap() {
        let (pw, ph) = (200u32, 300u32);
        let mut px = vec![255u8; (pw * ph * 4) as usize];
        for y in 0..ph {
            let v = (y as f32 * 0.8) as u8;
            for x in 0..pw {
                let o = ((y * pw + x) * 4) as usize;
                px[o..o + 3].copy_from_slice(&[v, v, v]);
            }
        }
        let map = EdgeMap::from_shot(&Shot::new(pw, ph, px, 2.0));
        let s = Snapper {
            display: (100.0, 150.0),
            windows: &[],
            edges: Some(&map),
        };
        assert!(!s.snap([50.0, 70.0]).1.y, "a gradient has no edge");
    }

    #[test]
    #[ignore]
    fn probe_a_real_screenshot() {
        let path = std::env::var("GLIMP_PROBE_IMAGE").expect("GLIMP_PROBE_IMAGE");
        let scale: f32 = std::env::var("GLIMP_PROBE_SCALE")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(1.0);
        let x: f32 = std::env::var("GLIMP_PROBE_X")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(100.0);
        let mut shot = crate::platform::image::decode_image(&std::fs::read(path).unwrap()).unwrap();
        shot.scale = scale;
        let map = EdgeMap::from_shot(&shot);
        let (w, h) = shot.point_size();
        let s = Snapper {
            display: (w, h),
            windows: &[],
            edges: Some(&map),
        };
        let mut last = None;
        if std::env::var("GLIMP_PROBE_AXIS").as_deref() == Ok("x") {
            let y: f32 = std::env::var("GLIMP_PROBE_Y")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(h / 2.0);
            for x in 0..w as usize {
                let (p, snapped) = s.snap([x as f32, y]);
                let hit = snapped.x.then_some(p[0]);
                if hit != last {
                    println!(
                        "pointer x {x:>4} -> {}",
                        hit.map_or("free".to_string(), |v| format!("snaps to {v}"))
                    );
                    last = hit;
                }
            }
            return;
        }
        for y in 0..h as usize {
            let (p, snapped) = s.snap([x, y as f32]);
            let hit = snapped.y.then_some(p[1]);
            if hit != last {
                println!(
                    "pointer y {y:>4} -> {}",
                    hit.map_or("free".to_string(), |v| format!("snaps to {v}"))
                );
                last = hit;
            }
        }
    }

    #[test]
    fn a_line_snaps_only_where_it_runs() {
        let map = EdgeMap::from_shot(&screen(200, 150, 60, 0, 50, 1000));
        let s = Snapper {
            display: (200.0, 150.0),
            windows: &[],
            edges: Some(&map),
        };
        assert!(s.snap([63.0, 30.0]).1.x);
        assert!(!s.snap([63.0, 120.0]).1.x);
    }
}
