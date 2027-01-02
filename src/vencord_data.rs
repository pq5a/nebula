//! A copy of what Vencord saved: settings, QuickCSS, themes and plugin data.
//!
//! Vencord keeps those in the browser profile, which can lose them: signing out clears it, and
//! the newest changes may not be written yet when an update restarts Nebula.
//!
//! A copy has two parts, each with a stamp of its own: the settings (`stamp`), and the themes and
//! plugin data (`storesStamp`). The page sends the parts that changed. Several windows can share
//! one profile, so each part only ever replaces an older one.
//!
//! `leftOut` names the themes and plugin data the page could not save, so that putting the copy
//! back does not take them for deleted ones. Copies from older versions do not have it.

use std::{
    collections::BTreeMap,
    fs, io,
    ops::Bound,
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
/// The next copy, until all of it is on the disk. It is left behind if Nebula ends before that.
const STAGED_NAME: &str = "vencord-data.tmp";
const BACKUP_AGE: Duration = Duration::from_secs(24 * 60 * 60);
const SCRIPT: &str = include_str!("vencord_data.js");
const MAX_BYTES: usize = 32 * 1024 * 1024;
/// A disk that hangs must not keep Nebula from closing.
const FLUSH_LIMIT: Duration = Duration::from_secs(5);
/// How long to wait before writing again what could not be written.
const RETRY_DELAY: Duration = Duration::from_millis(500);
/// Virus scanners and backup programs can keep a file to themselves for a moment.
const READ_RETRIES: u32 = 10;
const READ_RETRY_DELAY: Duration = Duration::from_millis(50);

const SETTINGS_PART: [&str; 2] = ["stamp", "settings"];
const STORES_PART: [&str; 4] = ["storesStamp", "themes", "data", "leftOut"];

/// What is still to be written for each profile, oldest first.
#[derive(Default)]
struct Queue {
    waiting: BTreeMap<PathBuf, Vec<String>>,
    /// The profile that was written last. The ones after it go first, so that a profile that
    /// cannot be written does not hold up the others.
    last: PathBuf,
    is_writing: bool,
    is_closed: bool,
}

impl Queue {
    fn take_next(&mut self) -> Option<(PathBuf, Vec<String>)> {
        let after = (Bound::Excluded(&self.last), Bound::Unbounded);
        let next = self.waiting.range::<PathBuf, _>(after).next();
        let (profile_dir, _) = next.or_else(|| self.waiting.iter().next())?;
        self.last = profile_dir.clone();
        self.waiting.remove_entry(&self.last)
    }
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
            let (profile_dir, texts) = {
                let mut queue = self
                    .changed
                    .wait_while(self.lock(), |queue| queue.waiting.is_empty())
                    .unwrap_or_else(|e| e.into_inner());
                let Some(next) = queue.take_next() else {
                    continue;
                };
                queue.is_writing = true;
                next
            };
            let copy = combine(&texts);
            let result = copy
                .as_ref()
                .map_or(Ok(()), |copy| save(&profile_dir, copy));
            let mut queue = self.lock();
            queue.is_writing = false;
            if let (Err(e), Some(copy)) = (&result, copy) {
                eprintln!("could not save Vencord's data yet: {e}");
                if !queue.is_closed {
                    let waiting = queue.waiting.entry(profile_dir).or_default();
                    waiting.insert(0, copy.to_string());
                }
            }
            drop(queue);
            self.changed.notify_all();
            if result.is_err() {
                thread::sleep(RETRY_DELAY);
            }
        }
    }
}

/// Saves copies on one thread of its own, as checking and writing megabytes takes a while.
#[derive(Clone)]
pub struct Writer(Arc<Shared>);

impl Writer {
    pub fn start() -> Self {
        let shared = Arc::new(Shared::default());
        let worker = shared.clone();
        thread::spawn(move || worker.write_forever());
        Self(shared)
    }

    /// Keeps trying if the disk refuses it.
    pub fn save(&self, profile_dir: PathBuf, text: String) {
        let mut queue = self.0.lock();
        if !queue.is_closed {
            queue.waiting.entry(profile_dir).or_default().push(text);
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

/// Reads a copy the page script made, if it has settings Vencord can read.
fn parse(text: &str) -> Option<Value> {
    if text.len() > MAX_BYTES {
        return None;
    }
    let copy = serde_json::from_str::<Value>(text).ok()?;
    let has_settings = copy["settings"]
        .as_str()
        .and_then(|settings| serde_json::from_str::<Value>(settings).ok())
        .is_some_and(|settings| settings.is_object());
    let is_store = |key: &str| copy.get(key).is_none_or(Value::is_object);
    let is_valid = has_settings && copy["stamp"].is_u64() && is_store("themes") && is_store("data");
    is_valid.then_some(copy)
}

/// Puts the parts of `newer` into `copy`, except those `copy` has a later version of.
fn merge(copy: &mut Value, newer: &Value) {
    for part in [&SETTINGS_PART[..], &STORES_PART[..]] {
        let stamp = |copy: &Value| copy[part[0]].as_u64().unwrap_or(0);
        let has_part = part[1..].iter().any(|key| newer.get(key).is_some());
        if !has_part || stamp(newer) < stamp(copy) {
            continue;
        }
        for key in part {
            if let Some(value) = newer.get(key) {
                copy[*key] = value.clone();
            }
        }
    }
}

/// Makes one copy of several. Anything the page script did not make is left out.
fn combine(texts: &[String]) -> Option<Value> {
    let mut copies = texts.iter().filter_map(|text| parse(text));
    let mut combined = copies.next()?;
    copies.for_each(|copy| merge(&mut combined, &copy));
    Some(combined)
}

/// Saves the copy for the client whose browser profile is in `profile_dir`.
fn save(profile_dir: &Path, copy: &Value) -> io::Result<()> {
    fs::create_dir_all(profile_dir)?;
    let file = profile_dir.join(FILE_NAME);
    let _lock = userdata::lock(&file)?;
    let mut merged = load(profile_dir)?.unwrap_or_else(|| copy.clone());
    merge(&mut merged, copy);
    if let Err(e) = back_up(profile_dir) {
        eprintln!("could not back up Vencord's data: {e}");
    }
    let text = merged.to_string();
    userdata::replace_file(&file, &profile_dir.join(STAGED_NAME), text.as_bytes())
}

/// Reads one saved copy. A missing or damaged one is `None`. One that cannot be read right now is
/// an error, as it must not be mistaken for a missing one and replaced.
fn read(file: &Path) -> io::Result<Option<Value>> {
    let mut retries_left = READ_RETRIES;
    loop {
        match fs::read(file) {
            Ok(bytes) => return Ok(std::str::from_utf8(&bytes).ok().and_then(parse)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(_) if retries_left > 0 => {
                retries_left -= 1;
                thread::sleep(READ_RETRY_DELAY);
            }
            Err(e) => return Err(e),
        }
    }
}

/// The newest copy that can be used.
fn load(profile_dir: &Path) -> io::Result<Option<Value>> {
    let saved = match read(&profile_dir.join(FILE_NAME))? {
        Some(copy) => Some(copy),
        None => read(&profile_dir.join(BACKUP_NAME))?,
    };
    // Half of one is damaged, which counts as missing. An outdated one has older stamps.
    let staged = read(&profile_dir.join(STAGED_NAME)).ok().flatten();
    Ok(match (saved, staged) {
        (Some(mut copy), Some(staged)) => {
            merge(&mut copy, &staged);
            Some(copy)
        }
        (saved, staged) => saved.or(staged),
    })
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
    match read(&profile_dir.join(FILE_NAME))? {
        Some(copy) => {
            let text = copy.to_string();
            userdata::replace_file(&backup, &backup.with_extension("tmp"), text.as_bytes())
        }
        None => Ok(()),
    }
}

/// The copy as a JSON string for a page, or `null` if there is none.
pub fn for_page(profile_dir: &Path) -> Value {
    let saved = load(profile_dir).unwrap_or_else(|e| {
        eprintln!("could not read Vencord's data: {e}");
        read(&profile_dir.join(BACKUP_NAME)).ok().flatten()
    });
    Value::from(saved.map(|copy| copy.to_string()))
}

/// The script that puts the copy back and keeps it current. Must run before Vencord.
pub fn script(profile_dir: &Path) -> String {
    format!(
        "window.__nebulaVencordSaved = {};\n{SCRIPT}",
        for_page(profile_dir)
    )
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("nebula-vencord-data-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    /// Settings that say which copy they came from.
    fn settings(stamp: u64) -> Value {
        json!({ "stamp": stamp, "settings": format!(r#"{{"plugins":{{}},"from":{stamp}}}"#) })
    }

    fn stores(stamp: u64, css: &str) -> Value {
        json!({ "storesStamp": stamp, "themes": { "a.css": css }, "data": { "VencordQuickCss": css } })
    }

    fn whole(stamp: u64) -> Value {
        let mut copy = settings(stamp);
        merge(&mut copy, &stores(stamp, &format!("a{{}}/*{stamp}*/")));
        copy
    }

    fn saved(dir: &Path) -> Value {
        parse(&fs::read_to_string(dir.join(FILE_NAME)).unwrap()).unwrap()
    }

    /// What the next page is given.
    fn given(dir: &Path) -> Option<Value> {
        let script = script(dir);
        let first = script.lines().next().unwrap();
        let text = first
            .strip_prefix("window.__nebulaVencordSaved = ")
            .and_then(|rest| rest.strip_suffix(';'))
            .unwrap();
        serde_json::from_str::<Option<String>>(text)
            .unwrap()
            .map(|copy| parse(&copy).unwrap())
    }

    #[test]
    fn a_saved_copy_reaches_the_next_page() {
        let dir = scratch("round-trip");
        assert_eq!(given(&dir), None);
        save(&dir, &whole(5)).unwrap();
        assert_eq!(given(&dir), Some(whole(5)));
    }

    #[test]
    fn saving_settings_keeps_the_themes_and_plugin_data() {
        let dir = scratch("parts");
        save(&dir, &whole(5)).unwrap();
        save(&dir, &settings(6)).unwrap();
        let copy = saved(&dir);
        assert_eq!(copy["settings"], settings(6)["settings"]);
        assert_eq!(copy["data"], whole(5)["data"]);
        assert_eq!(copy["storesStamp"], 5);
    }

    #[test]
    fn a_window_that_is_behind_cannot_undo_newer_parts() {
        let dir = scratch("behind");
        save(&dir, &whole(5)).unwrap();
        let mut late = settings(7);
        merge(&mut late, &stores(4, "old{}"));
        save(&dir, &late).unwrap();
        save(&dir, &settings(6)).unwrap();
        let copy = saved(&dir);
        assert_eq!(copy["settings"], settings(7)["settings"]);
        assert_eq!(copy["data"], whole(5)["data"]);
    }

    #[test]
    fn a_copy_from_before_there_were_two_stamps_is_still_used() {
        let dir = scratch("old-format");
        let old = json!({ "stamp": 5, "settings": "{}", "themes": {}, "data": { "a": 1 } });
        save(&dir, &old).unwrap();
        save(&dir, &settings(6)).unwrap();
        assert_eq!(saved(&dir)["data"], old["data"]);
        save(&dir, &whole(7)).unwrap();
        assert_eq!(saved(&dir), whole(7));
    }

    #[test]
    fn an_older_copy_is_used_when_the_newest_is_damaged() {
        let dir = scratch("backup");
        for stamp in 1..=3 {
            save(&dir, &whole(stamp)).unwrap();
        }
        fs::write(dir.join(FILE_NAME), "").unwrap();
        // Only the first copy was kept, as the others came on the same day.
        assert_eq!(given(&dir), Some(whole(1)));
        save(&dir, &whole(4)).unwrap();
        assert_eq!(given(&dir), Some(whole(4)));
    }

    #[test]
    fn a_copy_that_was_still_being_written_is_used() {
        let dir = scratch("staged");
        save(&dir, &whole(5)).unwrap();
        fs::write(dir.join(STAGED_NAME), whole(6).to_string()).unwrap();
        assert_eq!(given(&dir), Some(whole(6)));
        fs::write(dir.join(STAGED_NAME), whole(4).to_string()).unwrap();
        assert_eq!(given(&dir), Some(whole(5)));
        fs::write(dir.join(STAGED_NAME), &whole(7).to_string()[..40]).unwrap();
        assert_eq!(given(&dir), Some(whole(5)));
    }

    #[test]
    fn a_damaged_copy_never_replaces_the_backup() {
        let dir = scratch("backup-damaged");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(FILE_NAME), "").unwrap();
        save(&dir, &whole(5)).unwrap();
        assert!(!dir.join(BACKUP_NAME).exists());
    }

    #[test]
    fn the_writer_keeps_the_newest_copy_of_each_profile() {
        let (left, right) = (scratch("writer-left"), scratch("writer-right"));
        let writer = Writer::start();
        writer.save(left.clone(), whole(1).to_string());
        for stamp in 2..=50 {
            writer.save(left.clone(), settings(stamp).to_string());
        }
        writer.save(right.clone(), whole(7).to_string());
        writer.flush();
        assert_eq!(saved(&left)["settings"], settings(50)["settings"]);
        assert_eq!(saved(&left)["data"], whole(1)["data"]);
        assert_eq!(saved(&right), whole(7));
    }

    #[test]
    fn names_of_what_was_left_out_belong_to_their_stores() {
        let dir = scratch("left-out");
        let mut copy = whole(5);
        copy["leftOut"] = json!({ "stamp": 5, "themes": ["big.css"], "data": [] });
        save(&dir, &copy).unwrap();
        save(&dir, &settings(6)).unwrap();
        assert_eq!(saved(&dir)["leftOut"], copy["leftOut"]);
        let mut newer = whole(7);
        newer["leftOut"] = json!({ "stamp": 7, "themes": [], "data": [] });
        save(&dir, &newer).unwrap();
        assert_eq!(saved(&dir), newer);
    }

    #[test]
    fn a_profile_that_cannot_be_written_does_not_hold_up_the_others() {
        let (stuck, fine) = (scratch("rotate-a"), scratch("rotate-b"));
        // A file where the folder belongs makes every write fail.
        fs::write(&stuck, "").unwrap();
        let writer = Writer::start();
        writer.save(stuck.clone(), whole(1).to_string());
        writer.save(fine.clone(), whole(2).to_string());
        let is_written = (0..40).any(|_| {
            thread::sleep(Duration::from_millis(50));
            fine.join(FILE_NAME).exists()
        });
        assert!(is_written);
        fs::remove_file(&stuck).unwrap();
        writer.flush();
        assert_eq!(saved(&stuck), whole(1));
    }

    #[test]
    fn a_copy_the_disk_refuses_is_written_later() {
        let dir = scratch("writer-retry");
        // A file where the folder belongs makes every write fail.
        fs::write(&dir, "").unwrap();
        let writer = Writer::start();
        writer.save(dir.clone(), whole(1).to_string());
        thread::sleep(Duration::from_millis(100));
        writer.save(dir.clone(), settings(2).to_string());
        fs::remove_file(&dir).unwrap();
        writer.flush();
        assert_eq!(saved(&dir)["settings"], settings(2)["settings"]);
        assert_eq!(saved(&dir)["data"], whole(1)["data"]);
    }

    #[test]
    fn nothing_is_written_after_closing() {
        let dir = scratch("writer-closed");
        let writer = Writer::start();
        for stamp in 1..=20 {
            writer.save(dir.clone(), whole(stamp).to_string());
        }
        writer.close();
        let _ = fs::remove_file(dir.join(FILE_NAME));
        writer.save(dir.clone(), whole(21).to_string());
        writer.flush();
        thread::sleep(Duration::from_millis(50));
        assert!(!dir.join(FILE_NAME).exists());
    }

    #[test]
    fn a_bad_copy_never_replaces_a_good_one() {
        let dir = scratch("bad");
        let writer = Writer::start();
        writer.save(dir.clone(), whole(5).to_string());
        for bad in [
            "",
            "null",
            r#"{"stamp":6}"#,
            r#"{"stamp":6,"settings":"null"}"#,
            r#"{"stamp":6,"settings":"{}","themes":[]}"#,
            r#"{"settings":"{}"}"#,
        ] {
            assert!(parse(bad).is_none(), "{bad}");
            writer.save(dir.clone(), bad.to_owned());
        }
        writer.flush();
        assert_eq!(saved(&dir), whole(5));
    }

    #[test]
    fn a_damaged_file_is_ignored() {
        let dir = scratch("damaged");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(FILE_NAME), &whole(5).to_string()[..30]).unwrap();
        assert_eq!(given(&dir), None);
    }
}
