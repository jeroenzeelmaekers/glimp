use objc2::msg_send;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject};
use objc2_core_foundation::CGRect;
use objc2_foundation::{NSArray, NSData, NSDictionary, NSError, NSRange, NSString};

use crate::capture::shot::{Format, Shot};

#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub text: String,
    pub rect: [f32; 4],
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub text: String,
    pub rect: [f32; 4],
    pub words: Vec<Word>,
}

#[derive(Debug, Default, PartialEq)]
pub struct Recognized {
    pub lines: Vec<Line>,
    pub codes: Vec<String>,
}

impl Recognized {
    pub fn text(&self) -> String {
        let lines: Vec<&str> = self
            .lines
            .iter()
            .map(|l| l.text.as_str())
            .filter(|s| !s.trim().is_empty())
            .collect();
        let codes = self
            .codes
            .iter()
            .map(String::as_str)
            .filter(|c| !c.trim().is_empty() && !lines.contains(c));
        lines.iter().copied().chain(codes).collect::<Vec<_>>().join("\n")
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Purpose {
    Redact,
    Copy,
}

const VISION: &std::ffi::CStr = c"/System/Library/Frameworks/Vision.framework/Vision";
const ACCURATE: isize = 0;

fn vision_class(name: &std::ffi::CStr) -> Option<&'static AnyClass> {
    unsafe {
        libc::dlopen(VISION.as_ptr(), libc::RTLD_LAZY);
    }
    AnyClass::get(name)
}

fn points(bb: CGRect, (w, h): (f32, f32)) -> [f32; 4] {
    let (x, y, bw, bh) = (
        bb.origin.x as f32,
        bb.origin.y as f32,
        bb.size.width as f32,
        bb.size.height as f32,
    );
    [x * w, (1.0 - y - bh) * h, bw * w, bh * h]
}

fn utf16_range(text: &str, start: usize, end: usize) -> NSRange {
    let location = text[..start].encode_utf16().count();
    NSRange::new(location, text[start..end].encode_utf16().count())
}

fn word_spans(text: &str) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut start = None;
    for (i, c) in text.char_indices() {
        match (c.is_whitespace(), start) {
            (true, Some(s)) => {
                spans.push((s, i));
                start = None;
            }
            (false, None) => start = Some(i),
            _ => {}
        }
    }
    if let Some(s) = start {
        spans.push((s, text.len()));
    }
    spans
}

pub fn recognize(shot: &Shot) -> Result<Vec<Line>, String> {
    run(shot, Purpose::Redact).map(|found| found.lines)
}

pub fn read(shot: &Shot) -> Result<Recognized, String> {
    run(shot, Purpose::Copy)
}

fn run(shot: &Shot, purpose: Purpose) -> Result<Recognized, String> {
    let png = super::image::encode_image(shot, Format::Png)?;
    let size = shot.point_size();
    let copying = purpose == Purpose::Copy;
    super::pooled(|| unsafe {
        let handler_class = vision_class(c"VNImageRequestHandler").ok_or("text recognition isn't available")?;
        let request_class = vision_class(c"VNRecognizeTextRequest").ok_or("text recognition isn't available")?;
        let data = NSData::with_bytes(&png);
        let options = NSDictionary::<NSString, AnyObject>::new();
        let handler: objc2::rc::Allocated<AnyObject> = msg_send![handler_class, alloc];
        let handler: Retained<AnyObject> = msg_send![handler, initWithData: &*data, options: &*options];
        let request: Retained<AnyObject> = msg_send![request_class, new];
        let _: () = msg_send![&request, setRecognitionLevel: ACCURATE];
        let _: () = msg_send![&request, setUsesLanguageCorrection: copying];
        if copying {
            let _: () = msg_send![&request, setAutomaticallyDetectsLanguage: true];
        }
        let mut requests = vec![request.clone()];
        let barcodes = if copying {
            let class = vision_class(c"VNDetectBarcodesRequest").ok_or("code recognition isn't available")?;
            let barcodes: Retained<AnyObject> = msg_send![class, new];
            requests.push(barcodes.clone());
            Some(barcodes)
        } else {
            None
        };
        let requests = NSArray::from_retained_slice(&requests);
        let done: Result<(), Retained<NSError>> = msg_send![&handler, performRequests: &*requests, error: _];
        done.map_err(|e| e.localizedDescription().to_string())?;
        let results: Option<Retained<NSArray<AnyObject>>> = msg_send![&request, results];
        let mut lines = Vec::new();
        for observation in results.iter().flat_map(|r| r.iter()) {
            let candidates: Retained<NSArray<AnyObject>> = msg_send![&observation, topCandidates: 1usize];
            let Some(top) = candidates.firstObject() else { continue };
            let string: Retained<NSString> = msg_send![&top, string];
            let text = string.to_string();
            let line_box: CGRect = msg_send![&observation, boundingBox];
            let words = if copying {
                Vec::new()
            } else {
                word_spans(&text)
                    .into_iter()
                    .filter_map(|(start, end)| {
                        let range = utf16_range(&text, start, end);
                        let found: Result<Retained<AnyObject>, Retained<NSError>> =
                            msg_send![&top, boundingBoxForRange: range, error: _];
                        let found = found.ok()?;
                        let bb: CGRect = msg_send![&found, boundingBox];
                        Some(Word {
                            text: text[start..end].to_string(),
                            rect: points(bb, size),
                        })
                    })
                    .collect()
            };
            lines.push(Line {
                rect: points(line_box, size),
                text,
                words,
            });
        }
        let codes = barcodes
            .and_then(|b| {
                let found: Option<Retained<NSArray<AnyObject>>> = msg_send![&b, results];
                found
            })
            .map(|found| {
                found
                    .iter()
                    .filter_map(|o| {
                        let payload: Option<Retained<NSString>> = msg_send![&o, payloadStringValue];
                        payload.map(|s| s.to_string())
                    })
                    .collect()
            })
            .unwrap_or_default();
        Ok(Recognized { lines, codes })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_split_on_whitespace_in_utf16_units() {
        assert_eq!(word_spans("  mail me@x.io  now"), [(2, 6), (7, 14), (16, 19)]);
        let text = "é key";
        let [(a, b), (c, d)] = word_spans(text)[..] else {
            panic!()
        };
        assert_eq!(
            (utf16_range(text, a, b).length, utf16_range(text, c, d).location),
            (1, 2)
        );
    }

    #[test]
    fn vision_boxes_are_flipped_into_top_left_points() {
        let bb = CGRect::new(
            objc2_core_foundation::CGPoint::new(0.125, 0.25),
            objc2_core_foundation::CGSize::new(0.5, 0.25),
        );
        assert_eq!(points(bb, (200.0, 100.0)), [25.0, 50.0, 100.0, 25.0]);
    }

    #[test]
    fn codes_follow_the_text_once() {
        let line = |text: &str| Line {
            text: text.into(),
            rect: [0.0; 4],
            words: Vec::new(),
        };
        let found = Recognized {
            lines: vec![line("Hello"), line("https://example.com")],
            codes: vec!["https://example.com".into(), "WIFI:S:glimp;;".into()],
        };
        assert_eq!(found.text(), "Hello\nhttps://example.com\nWIFI:S:glimp;;");
        assert_eq!(Recognized::default().text(), "");
    }
}
