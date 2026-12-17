#![allow(unsafe_code)]

pub mod appearance;
pub mod apps;
pub mod desktop;
mod ffi;
pub mod image;
pub mod launch;
pub mod paths;
pub mod permission;
pub mod pointer;
pub mod screen;
pub mod text;

use objc2_app_kit::{
    NSPasteboard, NSPasteboardTypeFileURL, NSPasteboardTypePNG, NSPasteboardTypeString, NSPasteboardTypeTIFF,
};
use objc2_foundation::{NSData, NSString, NSURL};

pub fn pooled<T>(work: impl FnOnce() -> T) -> T {
    objc2::rc::autoreleasepool(|_| work())
}

pub(crate) struct SendPtr<T>(pub T);
unsafe impl<T> Send for SendPtr<T> {}

pub fn copy_png(png: &[u8]) -> bool {
    let pb = NSPasteboard::generalPasteboard();
    pb.clearContents();
    pb.setData_forType(Some(&NSData::with_bytes(png)), unsafe { NSPasteboardTypePNG })
}

pub enum ClipboardImage {
    File(std::path::PathBuf),
    Bytes(Vec<u8>),
}

pub fn clipboard_image() -> Option<ClipboardImage> {
    let pb = NSPasteboard::generalPasteboard();
    let file = pb
        .stringForType(unsafe { NSPasteboardTypeFileURL })
        .and_then(|url| NSURL::URLWithString(&url))
        .and_then(|url| url.path())
        .map(|path| std::path::PathBuf::from(path.to_string()));
    if let Some(path) = file {
        return Some(ClipboardImage::File(path));
    }
    [unsafe { NSPasteboardTypePNG }, unsafe { NSPasteboardTypeTIFF }]
        .into_iter()
        .find_map(|kind| pb.dataForType(kind))
        .map(|data| ClipboardImage::Bytes(data.to_vec()))
}

pub fn copy_text(text: &str) -> bool {
    let pb = NSPasteboard::generalPasteboard();
    pb.clearContents();
    pb.setString_forType(&NSString::from_str(text), unsafe { NSPasteboardTypeString })
}

pub fn pasted_image() -> Option<Vec<u8>> {
    let pb = NSPasteboard::generalPasteboard();
    [unsafe { NSPasteboardTypePNG }, unsafe { NSPasteboardTypeTIFF }]
        .into_iter()
        .find_map(|kind| pb.dataForType(kind))
        .map(|data| data.to_vec())
}

pub fn local_time(secs: u64) -> [i32; 6] {
    let secs = secs as libc::time_t;
    let tm = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&secs, &mut tm);
        tm
    };
    [
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec,
    ]
}

pub fn timestamp() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let [year, month, day, hour, minute, second] = local_time(secs);
    format!("{year:04}-{month:02}-{day:02} at {hour:02}.{minute:02}.{second:02}")
}

pub fn clock_time() -> String {
    timestamp()
        .rsplit(" at ")
        .next()
        .map_or_else(String::new, |t| t.rsplit_once('.').map_or(t, |(hm, _)| hm).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamp_has_the_macos_shape() {
        let t = timestamp();
        assert_eq!(t.len(), "2026-12-14 at 15.42.10".len(), "{t}");
        assert!(t.contains(" at "));
    }
}
