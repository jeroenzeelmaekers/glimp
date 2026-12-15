use std::path::{Path, PathBuf};

pub fn bundle_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    exe.ancestors()
        .find(|p| p.extension().is_some_and(|e| e == "app"))
        .map(Path::to_path_buf)
}

pub fn home_dir() -> PathBuf {
    std::env::var_os("HOME").map_or_else(|| PathBuf::from("/tmp"), PathBuf::from)
}

pub fn desktop_dir() -> PathBuf {
    home_dir().join("Desktop")
}

pub fn support_dir() -> PathBuf {
    home_dir().join("Library/Application Support/Glimp")
}

pub fn cache_dir() -> PathBuf {
    home_dir().join("Library/Caches/Glimp")
}

pub fn reveal_in_finder(path: &Path) {
    let _ = std::process::Command::new("/usr/bin/open").arg("-R").arg(path).spawn();
}
