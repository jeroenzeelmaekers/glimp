//! Where things are kept: the user's folders, Glimp's own, and showing a file in Finder.

use std::path::{Path, PathBuf};

/// The `.app` bundle Glimp is running from, when it is running from one.
pub fn bundle_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    exe.ancestors().find(|p| p.extension().is_some_and(|e| e == "app")).map(Path::to_path_buf)
}

pub fn home_dir() -> PathBuf {
    std::env::var_os("HOME").map_or_else(|| PathBuf::from("/tmp"), PathBuf::from)
}

pub fn desktop_dir() -> PathBuf {
    home_dir().join("Desktop")
}

/// `~/Library/Application Support/Glimp`
pub fn support_dir() -> PathBuf {
    home_dir().join("Library/Application Support/Glimp")
}

/// `~/Library/Caches/Glimp`, for captures the user hasn't saved yet.
pub fn cache_dir() -> PathBuf {
    home_dir().join("Library/Caches/Glimp")
}

/// Shows `path` selected in Finder.
pub fn reveal_in_finder(path: &Path) {
    let _ = std::process::Command::new("/usr/bin/open").arg("-R").arg(path).spawn();
}
