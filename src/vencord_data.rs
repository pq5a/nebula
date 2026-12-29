//! A copy of what Vencord saved: settings, QuickCSS, themes and plugin data.
//!
//! Vencord keeps those in the browser profile, which can lose them: signing out clears it, and
//! the newest changes may not be written yet when an update restarts Nebula.

use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex, MutexGuard},
    thread,
    time::Duration,
};

use serde_json::Value;

use crate::userdata;

const FILE_NAME: &str = "vencord-data.json";
/// An older copy, for when the newest one cannot be read.
const BACKUP_NAME: &str = "vencord-data.backup.json";
const BACKUP_AGE: Duration = Duration::from_secs(24 * 60 * 60);
const SCRIPT: &str = include_str!("vencord_data.js");
const MAX_BYTES: usize = 32 * 1024 * 1024;
/// A disk that hangs must not keep Nebula from closing.
const FLUSH_LIMIT: Duration = Duration::from_secs(5);

/// The newest copy of each profile that is still to be written.
#[derive(Default)]
struct Queue {
    waiting: BTreeMap<PathBuf, String>,
    is_writing: bool,
    is_closed: bool,
}

#[derive(Default)]
struct Shared {
    queue: Mutex<Queue>,
    changed: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn write_forever(&self) {
        loop {
            let (profile_dir, text) = {
                let mut queue = self
                    .changed
                    .wait_while(self.lock(), |queue| queue.waiting.is_empty())
                    .unwrap_or_else(|e| e.into_inner());
                let Some(next) = queue.waiting.pop_first() else {
                    continue;
                };
                queue.is_writing = true;
                next
            };
            if let Err(e) = save(&profile_dir, &text) {
                eprintln!("could not save Vencord's data: {e}");
            }
            self.lock().is_writing = false;
            self.changed.notify_all();
        }
    }
}

/// Saves copies on one thread of its own, as checking and writing megabytes takes a while.
pub struct Writer(Arc<Shared>);

impl Writer {
    pub fn start() -> Self {
        let shared = Arc::new(Shared::default());
        let worker = shared.clone();
        thread::spawn(move || worker.write_forever());
        Self(shared)
    }

    /// Replaces a copy of the same profile that is still waiting.
    pub fn save(&self, profile_dir: PathBuf, text: String) {
        let mut queue = self.0.lock();
        if !queue.is_closed {
            queue.waiting.insert(profile_dir, text);
            self.0.changed.notify_all();
        }
    }

    /// Returns once everything handed over so far is on the disk.
    pub fn flush(&self) {
        let _ = self
            .0
            .changed
            .wait_timeout_while(self.0.lock(), FLUSH_LIMIT, |queue| {
                queue.is_writing || !queue.waiting.is_empty()
            });
    }

    /// Drops what is waiting and refuses anything new. Nothing is written after this returns.
    pub fn close(&self) {
        let mut queue = self.0.lock();
        queue.is_closed = true;
        queue.waiting.clear();
        drop(
            self.0
                .changed
                .wait_while(queue, |queue| queue.is_writing)
                .unwrap_or_else(|e| e.into_inner()),
        );
    }
}

/// Whether `text` is a copy the page script made, with settings Vencord can read.
fn is_valid(text: &str) -> bool {
    if text.len() > MAX_BYTES {
        return false;
    }
    let Ok(copy) = serde_json::from_str::<Value>(text) else {
        return false;
    };
    let has_settings = copy["settings"]
        .as_str()
        .and_then(|settings| serde_json::from_str::<Value>(settings).ok())
        .is_some_and(|settings| settings.is_object());
    let is_store = |key: &str| copy.get(key).is_none_or(Value::is_object);
    has_settings && copy["stamp"].is_u64() && is_store("themes") && is_store("data")
}

/// Saves the copy for the client whose browser profile is in `profile_dir`.
fn save(profile_dir: &Path, text: &str) -> io::Result<()> {
    if !is_valid(text) {
        return Err(io::Error::other("the page sent something else"));
    }
    fs::create_dir_all(profile_dir)?;
    let file = profile_dir.join(FILE_NAME);
    let _lock = userdata::lock(&file)?;
    if let Err(e) = back_up(profile_dir) {
        eprintln!("could not back up Vencord's data: {e}");
    }
    userdata::replace_file(&file, &file.with_extension("tmp"), text.as_bytes())
}

fn read(file: &Path) -> Option<String> {
    fs::read_to_string(file).ok().filter(|text| is_valid(text))
}

/// Keeps the copy that is about to be replaced, at most once a day.
fn back_up(profile_dir: &Path) -> io::Result<()> {
    let backup = profile_dir.join(BACKUP_NAME);
    let is_recent = fs::metadata(&backup)
        .and_then(|info| info.modified())
        .is_ok_and(|at| at.elapsed().is_ok_and(|age| age < BACKUP_AGE));
    if is_recent {
        return Ok(());
    }
    match read(&profile_dir.join(FILE_NAME)) {
        Some(text) => {
            userdata::replace_file(&backup, &backup.with_extension("tmp"), text.as_bytes())
        }
        None => Ok(()),
    }
}

/// The script that puts the copy back and keeps it current. Must run before Vencord.
pub fn script(profile_dir: &Path) -> String {
    let saved = read(&profile_dir.join(FILE_NAME)).or_else(|| read(&profile_dir.join(BACKUP_NAME)));
    format!(
        "window.__nebulaVencordSaved = {};\n{SCRIPT}",
        Value::from(saved)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const COPY: &str =
        r#"{"stamp":5,"settings":"{\"plugins\":{}}","themes":{},"data":{"VencordQuickCss":"a{}"}}"#;

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("nebula-vencord-data-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn a_saved_copy_reaches_the_next_page() {
        let dir = scratch("round-trip");
        assert!(script(&dir).starts_with("window.__nebulaVencordSaved = null;"));
        save(&dir, COPY).unwrap();
        let expected = format!("window.__nebulaVencordSaved = {};", Value::from(COPY));
        assert!(script(&dir).starts_with(&expected));
    }

    #[test]
    fn an_older_copy_is_used_when_the_newest_is_damaged() {
        let dir = scratch("backup");
        for stamp in 1..=3 {
            save(&dir, &copy(stamp)).unwrap();
        }
        fs::write(dir.join(FILE_NAME), "").unwrap();
        // Only the first copy was kept, as the others came on the same day.
        let expected = format!("window.__nebulaVencordSaved = {};", Value::from(copy(1)));
        assert!(script(&dir).starts_with(&expected));
        save(&dir, &copy(4)).unwrap();
        let expected = format!("window.__nebulaVencordSaved = {};", Value::from(copy(4)));
        assert!(script(&dir).starts_with(&expected));
    }

    #[test]
    fn a_damaged_copy_never_replaces_the_backup() {
        let dir = scratch("backup-damaged");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(FILE_NAME), "").unwrap();
        save(&dir, COPY).unwrap();
        assert!(!dir.join(BACKUP_NAME).exists());
    }

    fn copy(stamp: usize) -> String {
        COPY.replacen('5', &stamp.to_string(), 1)
    }

    #[test]
    fn the_writer_keeps_the_newest_copy_of_each_profile() {
        let (left, right) = (scratch("writer-left"), scratch("writer-right"));
        let writer = Writer::start();
        for stamp in 1..=50 {
            writer.save(left.clone(), copy(stamp));
        }
        writer.save(right.clone(), copy(7));
        writer.flush();
        let read = |dir: &Path| fs::read_to_string(dir.join(FILE_NAME)).unwrap();
        assert_eq!(read(&left), copy(50));
        assert_eq!(read(&right), copy(7));
    }

    #[test]
    fn nothing_is_written_after_closing() {
        let dir = scratch("writer-closed");
        let writer = Writer::start();
        for stamp in 1..=20 {
            writer.save(dir.clone(), copy(stamp));
        }
        writer.close();
        let _ = fs::remove_file(dir.join(FILE_NAME));
        writer.save(dir.clone(), copy(21));
        writer.flush();
        thread::sleep(Duration::from_millis(50));
        assert!(!dir.join(FILE_NAME).exists());
    }

    #[test]
    fn a_bad_copy_never_replaces_a_good_one() {
        let dir = scratch("bad");
        save(&dir, COPY).unwrap();
        for bad in [
            "",
            "null",
            r#"{"stamp":6}"#,
            r#"{"stamp":6,"settings":"null"}"#,
            r#"{"stamp":6,"settings":"{}","themes":[]}"#,
            r#"{"settings":"{}"}"#,
        ] {
            assert!(save(&dir, bad).is_err(), "{bad}");
        }
        assert_eq!(fs::read_to_string(dir.join(FILE_NAME)).unwrap(), COPY);
    }

    #[test]
    fn a_damaged_file_is_ignored() {
        let dir = scratch("damaged");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(FILE_NAME), &COPY[..30]).unwrap();
        assert!(script(&dir).starts_with("window.__nebulaVencordSaved = null;"));
    }
}
