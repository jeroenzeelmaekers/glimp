use std::ffi::c_void;

use objc2_foundation::NSString;

use super::ffi::*;

const ON_SCREEN_ONLY: u32 = 1 | 16;

pub fn front_app_name() -> Option<String> {
    let pid = std::process::id() as i64;
    unsafe {
        let list = CGWindowListCopyWindowInfo(ON_SCREEN_ONLY, 0);
        if list.is_null() {
            return None;
        }
        let number = |dict: *const c_void, key: *const c_void| {
            let value = CFDictionaryGetValue(dict, key);
            let mut n: i64 = 0;
            (!value.is_null() && CFNumberGetValue(value, CF_NUMBER_I64, (&raw mut n).cast())).then_some(n)
        };
        let mut found = None;
        for i in 0..CFArrayGetCount(list) {
            let dict = CFArrayGetValueAtIndex(list, i);
            if dict.is_null() || number(dict, kCGWindowLayer) != Some(0) || number(dict, kCGWindowOwnerPID) == Some(pid)
            {
                continue;
            }
            let name = CFDictionaryGetValue(dict, kCGWindowOwnerName);
            if !name.is_null() {
                found = Some((*name.cast::<NSString>()).to_string());
                break;
            }
        }
        CFRelease(list);
        found.filter(|name| !name.trim().is_empty())
    }
}
