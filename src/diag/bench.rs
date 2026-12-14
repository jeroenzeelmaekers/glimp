//! `glimp --bench [image]`: times each step of the capture and editing pipeline on a real
//! full-display capture (or on `image`, read as a 2× capture), without any interface. The
//! numbers are medians of several runs, in milliseconds.

use std::time::Instant;

use crate::editor::annot::{self, Annotation, Tool};
use crate::capture::shot::Format;
use crate::picker::snap::{EdgeMap, Snapper};
use crate::editor::render;
use crate::platform;

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

/// Runs `f` `n` times and returns the median time in milliseconds with the last result.
fn time<T>(n: usize, mut f: impl FnMut() -> T) -> (f64, T) {
    let mut times = Vec::with_capacity(n);
    let mut last = None;
    for _ in 0..n {
        let started = Instant::now();
        let out = std::hint::black_box(f());
        times.push(started.elapsed().as_secs_f64() * 1e3);
        last = Some(out);
    }
    (median(times), last.expect("n is at least 1"))
}

fn row(name: &str, ms: f64, note: &str) {
    println!("{name:<34} {ms:>9.2} ms  {note}");
}

pub fn run(image: Option<&str>) -> i32 {
    let shot = match image {
        Some(path) => match std::fs::read(path).map_err(|e| e.to_string()).and_then(|b| platform::image::decode_image(&b)) {
            Ok(mut shot) => {
                shot.scale = 2.0;
                shot
            }
            Err(err) => {
                eprintln!("glimp: {path}: {err}");
                return 1;
            }
        },
        None => {
            if !platform::permission::has_capture_permission() {
                eprintln!("glimp: no Screen Recording permission; pass an image to benchmark on instead");
                return 2;
            }
            // The whole main display, the largest thing a capture can be.
            let bounds = platform::screen::main_display_bounds();
            let (cold, first) = time(1, || platform::screen::capture_rect(bounds));
            row("capture display (first call)", cold, "");
            let (relisted, _) = time(7, || {
                platform::screen::bench_forget_listing();
                platform::screen::capture_rect(bounds)
            });
            row("capture display (listing each time)", relisted, "");
            let (warm, shot) = time(7, || platform::screen::capture_rect(bounds));
            row("capture display (warm)", warm, "");
            let (query, _) = time(7, platform::screen::bench_content_query);
            row("  of which: what-can-be-captured", query, "");
            // How long the system's capture service stays quick after a capture, and whether a
            // throwaway capture of a few pixels wakes it for the real one.
            for idle in [100u64, 300, 700, 1500, 3000] {
                let mut times = Vec::new();
                for _ in 0..3 {
                    std::thread::sleep(std::time::Duration::from_millis(idle));
                    times.push(time(1, || platform::screen::capture_rect(bounds)).0);
                }
                row(&format!("capture display after {idle} ms idle"), median(times), "");
            }
            for gap in [0u64, 300, 1000] {
                let mut times = Vec::new();
                for _ in 0..3 {
                    std::thread::sleep(std::time::Duration::from_millis(2000));
                    let _ = platform::screen::capture_rect([bounds[0], bounds[1], 8.0, 8.0]);
                    std::thread::sleep(std::time::Duration::from_millis(gap));
                    times.push(time(1, || platform::screen::capture_rect(bounds)).0);
                }
                row(&format!("  woken by 8×8 capture {gap} ms before"), median(times), "");
            }
            let (small, _) = time(7, || platform::screen::capture_rect([bounds[0] + 100.0, bounds[1] + 100.0, 400.0, 300.0]));
            row("capture 400×300 pt (warm)", small, "");
            drop(first);
            match shot {
                Ok(shot) => shot,
                Err(err) => {
                    eprintln!("glimp: capture failed: {err}");
                    return 1;
                }
            }
        }
    };
    println!("-- on {}×{} px at {}× ({:.1} MB of pixels)", shot.width, shot.height, shot.scale, shot.rgba.len() as f64 / 1e6);

    let (ms, png) = time(5, || shot.png().expect("png"));
    row("encode PNG", ms, &format!("{:.2} MB", png.len() as f64 / 1e6));
    let (ms, _) = time(7, || shot.thumbnail(crate::surfaces::quick::THUMB_PX.0, crate::surfaces::quick::THUMB_PX.1));
    row("thumbnail", ms, "");
    for format in [Format::Jpeg, Format::Heic, Format::Webp] {
        let (ms, out) = time(1, || shot.encode(format));
        row(&format!("encode {}", format.label()), ms, &out.map_or_else(|e| e, |b| format!("{:.2} MB", b.len() as f64 / 1e6)));
    }
    let (ms, _) = time(5, || platform::image::decode_image(&png).expect("decode"));
    row("decode PNG", ms, "");

    let (ms, map) = time(5, || EdgeMap::from_shot(&shot));
    row("edge map from capture", ms, "");
    let (w, h) = shot.point_size();
    let windows = [[w * 0.1, h * 0.1, w * 0.6, h * 0.7], [w * 0.3, h * 0.2, w * 0.6, h * 0.7]];
    let snapper = Snapper { display: (w, h), windows: &windows, edges: Some(&map) };
    let points: Vec<[f32; 2]> = (0..2000).map(|i| [(i * 37 % w as usize) as f32 + 0.5, (i * 53 % h as usize) as f32 + 0.5]).collect();
    let (ms, _) = time(5, || points.iter().map(|p| snapper.snap(*p).0[0]).sum::<f32>());
    row("snap one pointer position", ms / points.len() as f64, "per pointer move");

    let region = [w * 0.2, h * 0.2, 400.0f32.min(w * 0.5), 300.0f32.min(h * 0.5)];
    let (ms, _) = time(7, || annot::blurred(&shot, region));
    row("blur 400×300 pt", ms, "per pointer move while dragging");
    let (ms, _) = time(7, || annot::mosaic(&shot, region));
    row("pixelate 400×300 pt", ms, "per pointer move while dragging");

    let mut marks = Vec::new();
    let mut arrow = Annotation::new(Tool::Arrow, [40.0, 40.0], [255, 59, 48], 4.0);
    arrow.b = [w * 0.5, h * 0.5];
    marks.push(arrow);
    let mut blur = Annotation::new(Tool::Blur, [region[0], region[1]], [0, 0, 0], 4.0);
    blur.b = [region[0] + region[2], region[1] + region[3]];
    marks.push(blur);
    let (ms, flat) = time(5, || render::flatten(&shot, &marks).expect("flatten"));
    row("export: flatten", ms, "");
    let backdrop = render::Backdrop::default();
    let (ms, _) = time(5, || render::with_backdrop(&flat, &backdrop).expect("backdrop"));
    row("export: background", ms, "");
    let (ms, _) = time(5, || shot.crop([10, 10, shot.width as usize / 2, shot.height as usize / 2]));
    row("crop to a quarter", ms, "");
    0
}
