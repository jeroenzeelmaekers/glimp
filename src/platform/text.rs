use objc2::msg_send;
use objc2::rc::Allocated;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject};
use objc2_core_graphics::CGImage;
use objc2_foundation::{NSArray, NSDictionary, NSError, NSString};

use super::image::opaque_image;
use super::pooled;
use crate::capture::shot::Shot;

#[link(name = "Vision", kind = "framework")]
unsafe extern "C" {}

const ACCURATE: isize = 0;

#[derive(Debug, Default, PartialEq)]
pub struct Recognized {
    pub lines: Vec<String>,
    pub codes: Vec<String>,
}

impl Recognized {
    pub fn text(&self) -> String {
        let mut parts: Vec<&str> = self.lines.iter().map(String::as_str).collect();
        parts.extend(
            self.codes
                .iter()
                .filter(|c| !self.lines.contains(c))
                .map(String::as_str),
        );
        parts.join("\n")
    }
}

fn class(name: &str) -> Result<&'static AnyClass, String> {
    AnyClass::get(&std::ffi::CString::new(name).map_err(|e| e.to_string())?)
        .ok_or_else(|| format!("{name} isn't available on this Mac"))
}

fn strings(
    observations: Option<Retained<NSArray<AnyObject>>>,
    read: impl Fn(&AnyObject) -> Option<String>,
) -> Vec<String> {
    observations
        .map(|list| {
            list.iter()
                .filter_map(|o| read(&o))
                .filter(|s| !s.trim().is_empty())
                .collect()
        })
        .unwrap_or_default()
}

pub fn recognize(shot: &Shot) -> Result<Recognized, String> {
    pooled(|| {
        let image = opaque_image(shot)?;
        let result = unsafe { run(&image) };
        drop(image);
        result
    })
}

unsafe fn run(image: &CGImage) -> Result<Recognized, String> {
    unsafe {
        let text: Retained<AnyObject> = msg_send![class("VNRecognizeTextRequest")?, new];
        let _: () = msg_send![&*text, setRecognitionLevel: ACCURATE];
        let _: () = msg_send![&*text, setUsesLanguageCorrection: true];
        let _: () = msg_send![&*text, setAutomaticallyDetectsLanguage: true];
        let codes: Retained<AnyObject> = msg_send![class("VNDetectBarcodesRequest")?, new];
        let blank: Allocated<AnyObject> = msg_send![class("VNImageRequestHandler")?, alloc];
        let handler: Option<Retained<AnyObject>> = msg_send![
            blank,
            initWithCGImage: image,
            options: &*NSDictionary::<NSString, AnyObject>::new()
        ];
        let handler = handler.ok_or("couldn't read the image")?;
        let requests = NSArray::from_retained_slice(&[text.clone(), codes.clone()]);
        let mut err: *mut NSError = std::ptr::null_mut();
        let ok: bool = msg_send![&*handler, performRequests: &*requests, error: &mut err];
        if !ok {
            return Err(if err.is_null() {
                "text recognition failed".into()
            } else {
                (*err).localizedDescription().to_string()
            });
        }
        let lines = strings(msg_send![&*text, results], |o| {
            let top: Retained<NSArray<AnyObject>> = msg_send![o, topCandidates: 1usize];
            let first = top.firstObject()?;
            let s: Retained<NSString> = msg_send![&*first, string];
            Some(s.to_string())
        });
        let codes = strings(msg_send![&*codes, results], |o| {
            let s: Option<Retained<NSString>> = msg_send![o, payloadStringValue];
            s.map(|s| s.to_string())
        });
        Ok(Recognized { lines, codes })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_follow_the_text_once() {
        let found = Recognized {
            lines: vec!["Hello".into(), "https://example.com".into()],
            codes: vec!["https://example.com".into(), "WIFI:S:glimp;;".into()],
        };
        assert_eq!(found.text(), "Hello\nhttps://example.com\nWIFI:S:glimp;;");
        assert_eq!(Recognized::default().text(), "");
    }
}
