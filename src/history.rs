use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::sync::{Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::capture::shot::Shot;
use crate::editor::{Doc, Editor, project, render};
use crate::{hub, platform};

pub const LISTED: usize = 10;
pub const MAX_KEPT: usize = LISTED;
const DAY_MS: u64 = 24 * 60 * 60 * 1000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub millis: u64,
    pub path: PathBuf,
}

impl Entry {
    fn at(dir: &Path, millis: u64) -> Entry {
        Entry {
            millis,
            path: dir.join(format!("{millis}.{}", project::EXTENSION)),
        }
    }

    pub fn id(&self) -> String {
        self.millis.to_string()
    }
}

pub fn dir() -> PathBuf {
    platform::paths::cache_dir().join("History")
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn parse_name(name: &str) -> Option<u64> {
    name.strip_suffix(project::EXTENSION)?.strip_suffix('.')?.parse().ok()
}

pub fn scan(dir: &Path) -> Vec<Entry> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| parse_name(&e.file_name().to_string_lossy()).map(|millis| Entry { millis, path: e.path() }))
        .collect()
}

pub fn split(mut entries: Vec<Entry>, now: u64, days: u32) -> (Vec<Entry>, Vec<Entry>) {
    entries.sort_by_key(|e| std::cmp::Reverse(e.millis));
    entries.dedup_by_key(|e| e.millis);
    let limit = u64::from(days) * DAY_MS;
    let (mut kept, mut gone) = (Vec::new(), Vec::new());
    for entry in entries {
        if days > 0 && now.saturating_sub(entry.millis) <= limit && kept.len() < MAX_KEPT {
            kept.push(entry);
        } else {
            gone.push(entry);
        }
    }
    (kept, gone)
}

fn next_millis(newest: Option<&Entry>, now: u64) -> u64 {
    newest.map_or(0, |e| e.millis + 1).max(now)
}

fn day_of(millis: u64) -> [i32; 3] {
    let [year, month, day, ..] = platform::local_time(millis / 1000);
    [year, month, day]
}

pub fn label(millis: u64, now: u64) -> String {
    let [year, month, day, hour, minute, second] = platform::local_time(millis / 1000);
    let clock = format!("{hour:02}.{minute:02}.{second:02}");
    if [year, month, day] == day_of(now) {
        format!("Today at {clock}")
    } else if [year, month, day] == day_of(now.saturating_sub(DAY_MS)) {
        format!("Yesterday at {clock}")
    } else {
        format!("{year:04}-{month:02}-{day:02} at {clock}")
    }
}

fn title(millis: u64) -> String {
    let [year, month, day, hour, minute, second] = platform::local_time(millis / 1000);
    format!("Capture {year:04}-{month:02}-{day:02} at {hour:02}.{minute:02}.{second:02}")
}

static ENTRIES: Mutex<Vec<Entry>> = Mutex::new(Vec::new());

fn listed() -> MutexGuard<'static, Vec<Entry>> {
    ENTRIES.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn entries() -> Vec<Entry> {
    listed().iter().take(LISTED).cloned().collect()
}

fn find(id: &str) -> Option<Entry> {
    listed().iter().find(|e| e.id() == id).cloned()
}

fn is_listed(path: &Path) -> bool {
    listed().iter().any(|e| e.path == path)
}

type Job = Box<dyn FnOnce() + Send>;
static QUEUE: Mutex<Option<Sender<Job>>> = Mutex::new(None);

fn queue(job: impl FnOnce() + Send + 'static) {
    let mut slot = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    let sender = slot.get_or_insert_with(|| {
        let (sender, jobs) = mpsc::channel::<Job>();
        let _ = std::thread::Builder::new()
            .name("glimp.history".into())
            .spawn(move || jobs.into_iter().for_each(platform::pooled));
        sender
    });
    if sender.send(Box::new(job)).is_err() {
        *slot = None;
    }
}

fn settle(change: impl FnOnce(&mut Vec<Entry>)) {
    let days = hub::prefs().history_days;
    let gone = {
        let mut list = listed();
        change(&mut list);
        let (kept, gone) = split(std::mem::take(&mut *list), now(), days);
        *list = kept;
        gone
    };
    for entry in gone {
        let _ = std::fs::remove_file(&entry.path);
    }
    hub::history_changed();
}

fn write(path: &Path, shot: &Shot, doc: &Doc) -> Result<(), String> {
    use std::os::unix::fs::DirBuilderExt;
    let bytes = project::encode(shot, doc)?;
    if let Some(dir) = path.parent() {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)
            .map_err(|e| e.to_string())?;
    }
    std::fs::write(path, bytes).map_err(|e| e.to_string())
}

fn read(path: &Path) -> Result<(Shot, Doc), String> {
    std::fs::read(path)
        .map_err(|e| e.to_string())
        .and_then(|bytes| project::decode(&bytes))
}

fn flattened(path: &Path) -> Result<Shot, String> {
    let (shot, doc) = read(path)?;
    render::export(&shot, &doc.items, doc.crop, doc.backdrop.as_ref())
}

pub fn load() {
    queue(|| {
        let found = scan(&dir());
        settle(|list| list.extend(found));
    });
}

pub fn retention_changed() {
    #[cfg(not(test))]
    queue(|| settle(|_| {}));
}

pub fn reserve() -> Option<PathBuf> {
    if hub::prefs().history_days == 0 {
        return None;
    }
    let mut list = listed();
    let entry = Entry::at(&dir(), next_millis(list.first(), now()));
    let path = entry.path.clone();
    list.insert(0, entry);
    Some(path)
}

pub fn record(shot: Shot, path: Option<PathBuf>) {
    let Some(path) = path else { return };
    queue(move || {
        if !is_listed(&path) {
            return;
        }
        match write(&path, &shot, &Doc::default()) {
            Ok(()) => settle(|_| {}),
            Err(err) => {
                eprintln!("glimp: couldn't keep the capture in history: {err}");
                settle(|list| list.retain(|e| e.path != path));
            }
        }
    });
}

pub fn attach(path: Option<PathBuf>) {
    if let (Some(hub), Some(path)) = (hub::get(), path) {
        hub.editor.update(move |e, _| e.history = Some(path));
    }
}

pub fn keep(e: &mut Editor) {
    let Some(path) = e.history.take() else { return };
    e.commit_text();
    let Some(shot) = e.shot.clone() else { return };
    let doc = e.doc.clone();
    queue(move || {
        if is_listed(&path)
            && let Err(err) = write(&path, &shot, &doc)
        {
            eprintln!("glimp: couldn't keep the marks in history: {err}");
        }
    });
}

pub fn open(id: &str) {
    let (Some(entry), Some(hub)) = (find(id), hub::get()) else {
        return;
    };
    hub.editor.update(move |e, _| {
        keep(e);
        queue(move || match read(&entry.path) {
            Ok((shot, doc)) => {
                hub::open_editor_titled(shot, title(entry.millis));
                if let Some(hub) = hub::get() {
                    hub.editor.update(move |e, _| {
                        e.restore_doc(doc);
                        e.history = Some(entry.path);
                    });
                }
            }
            Err(err) => hub::toast_error(format!("Couldn't open the capture: {err}")),
        });
    });
}

pub fn copy(id: &str) {
    let Some(entry) = find(id) else { return };
    queue(move || match flattened(&entry.path).and_then(|shot| shot.png()) {
        Ok(png) => {
            if let Some(hub) = hub::get() {
                hub.root.update(move |_, _| {
                    platform::copy_png(&png);
                });
            }
            hub::toast_done("Copied to clipboard".into());
        }
        Err(err) => hub::toast_error(format!("Couldn't copy: {err}")),
    });
}

pub fn save(id: &str) {
    let Some(entry) = find(id) else { return };
    let prefs = hub::prefs();
    queue(move || {
        let to = crate::capture::file::default_path(&prefs.save_dir, &prefs.file_prefix, prefs.format);
        let saved = std::fs::create_dir_all(&prefs.save_dir)
            .map_err(|e| e.to_string())
            .and_then(|()| flattened(&entry.path))
            .and_then(|shot| shot.save(&to, prefs.format));
        match saved {
            Ok(()) => hub::toast_done(format!(
                "Saved to {}",
                prefs.save_dir.file_name().map_or_else(
                    || prefs.save_dir.display().to_string(),
                    |n| n.to_string_lossy().into_owned()
                )
            )),
            Err(err) => hub::toast_error(format!("Couldn't save: {err}")),
        }
    });
}

pub fn delete(id: &str) {
    let Some(entry) = find(id) else { return };
    queue(move || {
        settle(|list| list.retain(|e| e.millis != entry.millis));
        let _ = std::fs::remove_file(&entry.path);
    });
}

pub fn clear() {
    queue(|| {
        let gone = std::mem::take(&mut *listed());
        for entry in gone.iter().chain(&scan(&dir())) {
            let _ = std::fs::remove_file(&entry.path);
        }
        hub::history_changed();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(millis: u64) -> Entry {
        Entry::at(Path::new("/nowhere"), millis)
    }

    fn millis(entries: &[Entry]) -> Vec<u64> {
        entries.iter().map(|e| e.millis).collect()
    }

    #[test]
    fn captures_older_than_the_retention_are_let_go() {
        let now = 10 * DAY_MS;
        let all = vec![
            entry(now - 8 * DAY_MS),
            entry(now - DAY_MS / 2),
            entry(now - 2 * DAY_MS),
        ];
        let (kept, gone) = split(all.clone(), now, 7);
        assert_eq!(millis(&kept), [now - DAY_MS / 2, now - 2 * DAY_MS], "newest first");
        assert_eq!(millis(&gone), [now - 8 * DAY_MS]);
        let (kept, _) = split(all.clone(), now, 1);
        assert_eq!(millis(&kept), [now - DAY_MS / 2]);
        let (kept, gone) = split(all, now, 0);
        assert!(kept.is_empty() && gone.len() == 3, "off keeps nothing");
    }

    #[test]
    fn history_holds_a_bounded_number_of_captures() {
        let now = DAY_MS;
        let all: Vec<Entry> = (0..MAX_KEPT as u64 + 5).map(|i| entry(now - i)).collect();
        let (kept, gone) = split(all, now, 30);
        assert_eq!(kept.len(), MAX_KEPT);
        assert_eq!(gone.len(), 5);
        assert!(
            gone.iter().all(|g| kept.iter().all(|k| k.millis > g.millis)),
            "the oldest go"
        );
    }

    #[test]
    fn a_capture_from_a_clock_set_back_is_kept() {
        let (kept, _) = split(vec![entry(5 * DAY_MS)], DAY_MS, 1);
        assert_eq!(kept.len(), 1);
    }

    #[test]
    fn only_project_files_named_by_time_are_history() {
        assert_eq!(parse_name("1765725730123.glimp"), Some(1_765_725_730_123));
        assert_eq!(parse_name("1765725730123.png"), None);
        assert_eq!(parse_name("notes.glimp"), None);
        assert_eq!(parse_name(".glimp"), None);
        assert_eq!(entry(42).path, Path::new("/nowhere/42.glimp"));
    }

    #[test]
    fn two_captures_in_the_same_millisecond_get_their_own_names() {
        assert_eq!(next_millis(None, 500), 500);
        assert_eq!(next_millis(Some(&entry(500)), 500), 501);
        assert_eq!(next_millis(Some(&entry(400)), 500), 500);
    }

    #[test]
    fn recent_captures_are_named_by_day() {
        let now = now();
        assert!(label(now, now).starts_with("Today at "), "{}", label(now, now));
        assert!(label(now - DAY_MS, now).starts_with("Yesterday at "));
        let old = label(now - 9 * DAY_MS, now);
        assert_eq!(old.len(), "2026-12-14 at 15.42.10".len(), "{old}");
        assert!(title(now).starts_with("Capture "));
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("glimp-history-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn a_kept_capture_reopens_with_its_marks() {
        let dir = scratch("reopen");
        let shot = Shot::new(4, 3, [10, 20, 30, 255].repeat(12), 2.0);
        let mut doc = Doc::default();
        let mut arrow =
            crate::editor::annot::Annotation::new(crate::editor::annot::Tool::Arrow, [0.5, 0.5], [255, 59, 48], 4.0);
        arrow.b = [1.5, 1.0];
        doc.items.push(arrow);
        let kept = Entry::at(&dir, 1_000);
        write(&kept.path, &shot, &doc).unwrap();
        std::fs::write(dir.join("stray.png"), b"not history").unwrap();
        assert_eq!(scan(&dir), std::slice::from_ref(&kept), "only history files are listed");
        let (back, marks) = read(&kept.path).unwrap();
        assert_eq!((back.width, back.height, back.scale), (4, 3, 2.0));
        assert_eq!(marks, doc, "the marks are still separate and editable");
        assert!(flattened(&kept.path).is_ok());
        let mode = std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&dir).unwrap().permissions());
        assert_eq!(mode & 0o777, 0o700, "only the user can read the history");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
