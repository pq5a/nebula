//! The settings file. Saves made with `set_later` are written in order on a thread of their own,
//! as the disk, another window or a virus scanner can keep one waiting. Every reader here sees
//! them at once.

use std::{
    cell::RefCell,
    collections::{BTreeMap, VecDeque},
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{Condvar, Mutex, MutexGuard},
    thread,
    time::Duration,
};

const FILE_NAME: &str = "user-data.txt";

const LEGACY: [(&str, &str, bool); 8] = [
    ("theme", "theme.txt", false),
    ("custom-theme", "custom-theme.txt", false),
    ("throttle", "throttle.txt", false),
    ("cursor", "cursor.txt", false),
    ("glass", "glass.txt", false),
    ("dock", "dock.txt", false),
    ("setup-done", "setup-done.txt", true),
    ("no-vencord", "no-vencord", true),
];

const LOCK_RETRY_DELAY: Duration = Duration::from_millis(20);
/// Five seconds, as a busy PC can take a while to write the file. The wait is normally none.
const LOCK_RETRIES: u32 = 250;
/// A virus scanner or editor holds a file for a moment only.
const BUSY_RETRIES: u32 = 10;
/// How long closing may wait for the last saves.
const FLUSH_LIMIT: Duration = Duration::from_secs(10);

type Settings = BTreeMap<String, String>;
/// A key and its new value, or none to remove it.
type Change = (String, Option<String>);

enum Step {
    Change(PathBuf, Change),
    /// Something to do once everything before it is on the disk.
    Then(Option<Box<dyn FnOnce() + Send>>),
}

struct Queue {
    steps: VecDeque<Step>,
    has_worker: bool,
    on_error: Option<Box<dyn Fn(String) + Send>>,
}

/// Steps stay in here until they are done, so a reader can add what is not on the disk yet.
static QUEUE: Mutex<Queue> = Mutex::new(Queue {
    steps: VecDeque::new(),
    has_worker: false,
    on_error: None,
});
static QUEUE_CHANGED: Condvar = Condvar::new();
/// Held by whoever writes. Readers never wait for it.
static WRITER: Mutex<()> = Mutex::new(());

thread_local! {
    /// What `read_once` read, and from which folder.
    static SNAPSHOT: RefCell<Option<(PathBuf, Result<Settings, io::ErrorKind>)>> =
        const { RefCell::new(None) };
}

fn queue() -> MutexGuard<'static, Queue> {
    QUEUE.lock().unwrap_or_else(|e| e.into_inner())
}

fn path(data_dir: &Path) -> PathBuf {
    data_dir.join(FILE_NAME)
}

/// Reads UTF-8 or UTF-16 text. Notepad and PowerShell can save a hand-edited file as either.
/// Bytes that are neither are replaced, so one bad character cannot lose every setting.
fn decode(bytes: &[u8]) -> String {
    let utf16 = |to_unit: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| to_unit(*pair))
            .collect();
        String::from_utf16_lossy(&units)
    };
    let text = match bytes {
        [0xff, 0xfe, ..] => utf16(u16::from_le_bytes),
        [0xfe, 0xff, ..] => utf16(u16::from_be_bytes),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    };
    text.trim_start_matches('\u{feff}').to_owned()
}

fn parse(text: &str) -> Settings {
    text.lines()
        .filter_map(|line| {
            let (key, value) = line.split_once('=')?;
            let key = key.trim();
            (!key.is_empty()).then(|| (key.to_owned(), value.trim().to_owned()))
        })
        .collect()
}

fn clean(value: &str) -> String {
    value.replace(['\r', '\n'], " ").trim().to_owned()
}

/// Runs `open` again while another program has the file open.
fn retry_busy<T>(mut open: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    /// Access denied, sharing violation and lock violation.
    const BUSY: [i32; 3] = [5, 32, 33];
    let mut retries_left = BUSY_RETRIES;
    loop {
        match open() {
            Err(e) if retries_left > 0 && e.raw_os_error().is_some_and(|n| BUSY.contains(&n)) => {
                retries_left -= 1;
                thread::sleep(LOCK_RETRY_DELAY);
            }
            result => return result,
        }
    }
}

pub fn read_file(file: &Path) -> io::Result<Vec<u8>> {
    retry_busy(|| fs::read(file))
}

/// Settings from the files of older versions, and those files. One that cannot be read is left
/// out, so it is not removed either.
fn read_legacy(data_dir: &Path) -> (Settings, Vec<PathBuf>) {
    let mut map = Settings::new();
    let mut found = Vec::new();
    for (key, file, flag) in LEGACY {
        let old = data_dir.join(file);
        if !old.exists() {
            continue;
        }
        let value = if flag {
            "yes".to_owned()
        } else {
            match read_file(&old) {
                Ok(bytes) => clean(&decode(&bytes)),
                Err(e) => {
                    eprintln!("could not read {}: {e}", old.display());
                    continue;
                }
            }
        };
        map.insert(key.to_owned(), value);
        found.push(old);
    }
    (map, found)
}

/// What is on the disk, and the old files it came from if there is no new one yet.
fn load(data_dir: &Path) -> io::Result<(Settings, Vec<PathBuf>)> {
    match read_file(&path(data_dir)) {
        Ok(bytes) => Ok((parse(&decode(&bytes)), Vec::new())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(read_legacy(data_dir)),
        Err(e) => Err(e),
    }
}

/// Moves the settings of older versions into the one file there is now.
pub fn move_old_files(data_dir: &Path) {
    let has_old = || LEGACY.iter().any(|(_, old, _)| data_dir.join(old).exists());
    if !path(data_dir).exists() && has_old() {
        if let Err(e) = update(data_dir, |_| {}) {
            eprintln!("could not move the old settings: {e}");
        }
    }
}

/// Held while a saved file changes, so two running copies cannot overwrite each other.
pub fn lock(path: &Path) -> io::Result<fs::File> {
    const ERROR_SHARING_VIOLATION: i32 = 32;
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(false);
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::share_mode(&mut options, 0);
    let file = path.with_extension("lock");
    let mut retries_left = LOCK_RETRIES;
    loop {
        match options.open(&file) {
            Err(e) if retries_left > 0 && e.raw_os_error() == Some(ERROR_SHARING_VIOLATION) => {
                retries_left -= 1;
                thread::sleep(LOCK_RETRY_DELAY);
            }
            result => return result,
        }
    }
}

/// Replaces a file in one step. The new contents reach the disk first, so losing power
/// leaves the old file or the new one, never an empty one.
pub fn replace_file(file: &Path, staged: &Path, contents: &[u8]) -> io::Result<()> {
    let result = retry_busy(|| fs::File::create(staged))
        .and_then(|mut staged_file| {
            staged_file.write_all(contents)?;
            staged_file.sync_all()
        })
        .and_then(|()| retry_busy(|| fs::rename(staged, file)));
    if result.is_err() {
        let _ = fs::remove_file(staged);
    }
    result
}

fn write_all(data_dir: &Path, map: &Settings) -> io::Result<()> {
    let text: String = map.iter().map(|(k, v)| format!("{k}={v}\n")).collect();
    let tmp = data_dir.join(format!("{FILE_NAME}.tmp"));
    replace_file(&path(data_dir), &tmp, text.as_bytes())
}

/// The changes for this folder that are not on the disk yet.
fn waiting(data_dir: &Path) -> Vec<Change> {
    let queue = queue();
    let changes = queue.steps.iter().filter_map(|step| match step {
        Step::Change(dir, change) if dir == data_dir => Some(change.clone()),
        _ => None,
    });
    changes.collect()
}

/// Takes the first `count` changes for this folder out of the queue.
fn forget(data_dir: &Path, mut count: usize) {
    queue().steps.retain(|step| {
        let is_done = count > 0 && matches!(step, Step::Change(dir, _) if dir == data_dir);
        count -= usize::from(is_done);
        !is_done
    });
    QUEUE_CHANGED.notify_all();
}

fn apply(map: &mut Settings, changes: Vec<Change>) {
    for (key, value) in changes {
        match value {
            Some(value) => map.insert(key, value),
            None => map.remove(&key),
        };
    }
}

fn write_changed<T>(data_dir: &Path, change: impl FnOnce(&mut Settings) -> T) -> io::Result<T> {
    fs::create_dir_all(data_dir)?;
    let _file_lock = lock(&path(data_dir))?;
    let changes = waiting(data_dir);
    let count = changes.len();
    let (mut map, old_files) = load(data_dir)?;
    // Made before this one, so they go first.
    apply(&mut map, changes);
    let result = change(&mut map);
    write_all(data_dir, &map)?;
    forget(data_dir, count);
    for old in old_files {
        let _ = fs::remove_file(old);
    }
    Ok(result)
}

/// Changes the list in one step that no other copy of Nebula can get in between. Saves now,
/// together with everything that is still waiting.
pub fn update<T>(data_dir: &Path, change: impl FnOnce(&mut Settings) -> T) -> io::Result<T> {
    let _writer = WRITER.lock().unwrap_or_else(|e| e.into_inner());
    write_changed(data_dir, change)
}

fn write_waiting(data_dir: &Path) {
    let _writer = WRITER.lock().unwrap_or_else(|e| e.into_inner());
    let count = waiting(data_dir).len();
    // Something saved meanwhile may have taken them along.
    if count == 0 {
        return;
    }
    if let Err(e) = write_changed(data_dir, |_| {}) {
        // Dropped, so what is shown and what is saved are the same again.
        forget(data_dir, count);
        eprintln!("could not save the settings: {e}");
        if let Some(on_error) = &queue().on_error {
            on_error(e.to_string());
        }
    }
}

enum Job {
    Write(PathBuf),
    Run(Option<Box<dyn FnOnce() + Send>>),
}

fn work() {
    loop {
        let job = {
            let mut queue = QUEUE_CHANGED
                .wait_while(queue(), |queue| queue.steps.is_empty())
                .unwrap_or_else(|e| e.into_inner());
            match queue.steps.front_mut() {
                Some(Step::Change(data_dir, _)) => Job::Write(data_dir.clone()),
                Some(Step::Then(run)) => Job::Run(run.take()),
                None => continue,
            }
        };
        match job {
            Job::Write(data_dir) => write_waiting(&data_dir),
            Job::Run(run) => {
                if let Some(run) = run {
                    run();
                }
                // Still the first one, as only this thread takes these out.
                queue().steps.pop_front();
                QUEUE_CHANGED.notify_all();
            }
        }
    }
}

/// Called with what went wrong when a save from `set_later` or `remove_later` fails.
pub fn on_error(run: impl Fn(String) + Send + 'static) {
    queue().on_error = Some(Box::new(run));
}

fn save_later(data_dir: &Path, key: &str, value: Option<String>) -> io::Result<()> {
    let has_worker = {
        let mut queue = queue();
        if !queue.has_worker {
            queue.has_worker = thread::Builder::new().spawn(work).is_ok();
        }
        let change = (key.to_owned(), value);
        queue
            .steps
            .push_back(Step::Change(data_dir.to_owned(), change));
        queue.has_worker
    };
    QUEUE_CHANGED.notify_all();
    if has_worker {
        return Ok(());
    }
    update(data_dir, |_| {})
}

/// Like `set`, without waiting for the disk. Call `flush` before the program ends.
pub fn set_later(data_dir: &Path, key: &str, value: &str) -> io::Result<()> {
    save_later(data_dir, key, Some(clean(value)))
}

/// Like `remove`, without waiting for the disk.
pub fn remove_later(data_dir: &Path, key: &str) -> io::Result<()> {
    save_later(data_dir, key, None)
}

/// Runs something once everything handed over so far is on the disk.
pub fn after_saves(run: impl FnOnce() + Send + 'static) {
    let mut queue = queue();
    if queue.steps.is_empty() {
        drop(queue);
        return run();
    }
    queue.steps.push_back(Step::Then(Some(Box::new(run))));
    QUEUE_CHANGED.notify_all();
}

/// Returns once everything handed over so far is on the disk, or could not be saved.
pub fn flush() {
    drop(QUEUE_CHANGED.wait_timeout_while(queue(), FLUSH_LIMIT, |queue| !queue.steps.is_empty()));
}

/// Every setting, as of now.
pub fn read(data_dir: &Path) -> io::Result<Settings> {
    // Looked at first. One that gets saved meanwhile is then found twice, and never missed.
    let changes = waiting(data_dir);
    let (mut map, _) = load(data_dir)?;
    apply(&mut map, changes);
    Ok(map)
}

/// Reads the file one time for everything `run` asks for. `run` must not save anything.
pub fn read_once<T>(data_dir: &Path, run: impl FnOnce() -> T) -> T {
    let is_read = SNAPSHOT.with_borrow(|snapshot| {
        snapshot
            .as_ref()
            .is_some_and(|(known, _)| known == data_dir)
    });
    if is_read {
        return run();
    }
    let map = read(data_dir).map_err(|e| e.kind());
    let before = SNAPSHOT.replace(Some((data_dir.to_owned(), map)));
    let result = run();
    SNAPSHOT.set(before);
    result
}

pub fn get(data_dir: &Path, key: &str) -> Option<String> {
    try_get(data_dir, key).ok()?
}

/// Like `get`, but tells a value that is missing from a file that cannot be read.
pub fn try_get(data_dir: &Path, key: &str) -> io::Result<Option<String>> {
    let known = SNAPSHOT.with_borrow(|snapshot| {
        let (known, map) = snapshot.as_ref()?;
        (known == data_dir).then(|| match map {
            Ok(map) => Ok(map.get(key).cloned()),
            Err(kind) => Err(io::Error::from(*kind)),
        })
    });
    known.unwrap_or_else(|| Ok(read(data_dir)?.remove(key)))
}

/// Returns once the value is on the disk. In the window's own thread, use `set_later`.
pub fn set(data_dir: &Path, key: &str, value: &str) -> io::Result<()> {
    update(data_dir, |map| {
        map.insert(key.to_owned(), clean(value));
    })
}

pub fn remove(data_dir: &Path, key: &str) -> io::Result<()> {
    update(data_dir, |map| {
        map.remove(key);
    })
}

/// Sets every key in `keys` to its value in `values`, removing the ones that have none.
pub fn replace(data_dir: &Path, keys: &[&str], values: &Settings) -> io::Result<()> {
    update(data_dir, |map| {
        for key in keys {
            match values.get(*key) {
                Some(value) => map.insert((*key).to_owned(), clean(value)),
                None => map.remove(*key),
            };
        }
    })
}

/// An empty folder for a test, which is removed again at its end.
#[cfg(test)]
pub struct Scratch(PathBuf);

#[cfg(test)]
impl Scratch {
    pub fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("nebula-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

#[cfg(test)]
impl std::ops::Deref for Scratch {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

#[cfg(test)]
impl Drop for Scratch {
    fn drop(&mut self) {
        flush();
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    };

    use super::*;

    fn scratch(name: &str) -> Scratch {
        Scratch::new(&format!("userdata-{name}"))
    }

    #[test]
    fn parse_skips_lines_without_a_key() {
        let map = parse("theme = midnight \n\nnot a pair\n=orphan\ncursor=ring\n");
        assert_eq!(map.get("theme").map(String::as_str), Some("midnight"));
        assert_eq!(map.get("cursor").map(String::as_str), Some("ring"));
        assert_eq!(map.len(), 2);
    }

    #[test]
    fn parse_ignores_a_byte_order_mark() {
        let map = parse(&decode("\u{feff}no-vencord=yes\r\n".as_bytes()));
        assert_eq!(map.get("no-vencord").map(String::as_str), Some("yes"));
    }

    #[test]
    fn a_file_in_another_encoding_is_read_and_can_be_changed() {
        let text = "\u{feff}setup-done=yes\r\ntheme=rose\r\n";
        let le: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let be: Vec<u8> = text.encode_utf16().flat_map(u16::to_be_bytes).collect();
        let ansi = b"city=K\xf6ln\nsetup-done=yes\ntheme=rose\n".to_vec();
        for (name, bytes) in [("le", le), ("be", be), ("ansi", ansi)] {
            let dir = scratch(name);
            fs::write(path(&dir), bytes).unwrap();
            assert_eq!(get(&dir, "setup-done").as_deref(), Some("yes"), "{name}");
            set(&dir, "glass", "on").unwrap();
            assert_eq!(get(&dir, "theme").as_deref(), Some("rose"), "{name}");
            assert!(fs::read_to_string(path(&dir)).is_ok(), "{name}");
        }
    }

    #[test]
    fn set_get_and_remove_round_trip() {
        let dir = scratch("round-trip");
        assert_eq!(get(&dir, "glass"), None);
        set(&dir, "glass", "on").unwrap();
        set(
            &dir,
            "custom-theme",
            r##"{"bg":"#0d0a1f","accent":"#a78bfa"}"##,
        )
        .unwrap();
        assert_eq!(get(&dir, "glass").as_deref(), Some("on"));
        assert_eq!(
            get(&dir, "custom-theme").as_deref(),
            Some(r##"{"bg":"#0d0a1f","accent":"#a78bfa"}"##)
        );
        remove(&dir, "glass").unwrap();
        assert_eq!(get(&dir, "glass"), None);
        assert_eq!(
            get(&dir, "custom-theme").as_deref(),
            Some(r##"{"bg":"#0d0a1f","accent":"#a78bfa"}"##)
        );
        assert!(path(&dir).exists());
    }

    #[test]
    fn values_stay_on_one_line() {
        let dir = scratch("one-line");
        set(&dir, "theme", "rose\nthrottle=off").unwrap();
        assert_eq!(get(&dir, "theme").as_deref(), Some("rose throttle=off"));
        assert_eq!(get(&dir, "throttle"), None);
    }

    #[test]
    fn old_files_are_folded_in_and_removed() {
        let dir = scratch("migrate");
        fs::write(dir.join("theme.txt"), "midnight").unwrap();
        fs::write(dir.join("throttle.txt"), "off").unwrap();
        fs::write(dir.join("setup-done.txt"), "done").unwrap();
        fs::write(dir.join("no-vencord"), "").unwrap();
        fs::write(dir.join("dock.txt"), "on\n").unwrap();

        assert_eq!(get(&dir, "theme").as_deref(), Some("midnight"));
        assert_eq!(get(&dir, "throttle").as_deref(), Some("off"));
        assert_eq!(get(&dir, "dock").as_deref(), Some("on"));
        assert_eq!(get(&dir, "setup-done").as_deref(), Some("yes"));
        assert_eq!(get(&dir, "no-vencord").as_deref(), Some("yes"));
        assert_eq!(get(&dir, "glass"), None);
        // Reading alone changes nothing, as another window may be doing the same.
        assert!(dir.join("theme.txt").exists() && !path(&dir).exists());

        move_old_files(&dir);
        assert_eq!(get(&dir, "theme").as_deref(), Some("midnight"));
        assert!(!dir.join("theme.txt").exists());
        assert!(!dir.join("no-vencord").exists());
        assert!(path(&dir).exists());
    }

    #[cfg(windows)]
    fn hold(file: &Path) -> fs::File {
        use std::os::windows::fs::OpenOptionsExt;
        let mut options = fs::OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        options.share_mode(0).open(file).unwrap()
    }

    #[cfg(windows)]
    #[test]
    fn an_old_file_that_cannot_be_read_is_kept() {
        let dir = scratch("migrate-busy");
        fs::write(dir.join("theme.txt"), "midnight").unwrap();
        fs::write(dir.join("glass.txt"), "on").unwrap();
        let held = hold(&dir.join("theme.txt"));
        move_old_files(&dir);
        drop(held);
        assert_eq!(get(&dir, "theme"), None);
        assert_eq!(get(&dir, "glass").as_deref(), Some("on"));
        assert!(dir.join("theme.txt").exists() && !dir.join("glass.txt").exists());
    }

    #[cfg(windows)]
    #[test]
    fn a_later_save_is_seen_at_once_and_keeps_its_place() {
        let dir = scratch("later");
        set(&dir, "theme", "rose").unwrap();
        let held = hold(&path(&dir).with_extension("lock"));
        set_later(&dir, "theme", "ember").unwrap();
        set_later(&dir, "theme", "solar").unwrap();
        set_later(&dir, "glass", "on").unwrap();
        remove_later(&dir, "glass").unwrap();
        let has_run = Arc::new(AtomicBool::new(false));
        let flag = has_run.clone();
        after_saves(move || flag.store(true, Ordering::SeqCst));
        assert_eq!(get(&dir, "theme").as_deref(), Some("solar"));
        assert_eq!(get(&dir, "glass"), None);
        assert!(fs::read_to_string(path(&dir)).unwrap().contains("rose"));
        assert!(!has_run.load(Ordering::SeqCst));

        drop(held);
        set(&dir, "dock", "on").unwrap();
        flush();
        let text = fs::read_to_string(path(&dir)).unwrap();
        assert_eq!(text, "dock=on\ntheme=solar\n");
        assert!(has_run.load(Ordering::SeqCst));
    }

    #[cfg(windows)]
    #[test]
    fn a_file_that_is_busy_for_a_moment_is_read_and_replaced() {
        let dir = scratch("busy");
        set(&dir, "theme", "rose").unwrap();
        for change in [false, true] {
            let held = hold(&path(&dir));
            let release = thread::spawn(move || {
                thread::sleep(Duration::from_millis(60));
                drop(held);
            });
            if change {
                set(&dir, "glass", "on").unwrap();
            }
            assert_eq!(try_get(&dir, "theme").unwrap().as_deref(), Some("rose"));
            release.join().unwrap();
        }
        assert_eq!(get(&dir, "glass").as_deref(), Some("on"));
    }

    #[test]
    fn a_failed_replacement_leaves_no_staged_file() {
        let dir = scratch("staged");
        let (file, staged) = (dir.join("folder"), dir.join("folder.tmp"));
        // A folder that is not empty cannot be replaced by a file.
        fs::create_dir_all(file.join("inside")).unwrap();
        assert!(replace_file(&file, &staged, b"secret").is_err());
        assert!(!staged.exists());
    }

    #[test]
    fn one_read_serves_everything_inside() {
        let dir = scratch("once");
        set(&dir, "theme", "rose").unwrap();
        read_once(&dir, || {
            fs::write(path(&dir), "theme=ember\n").unwrap();
            assert_eq!(get(&dir, "theme").as_deref(), Some("rose"));
            read_once(&dir, || {
                assert_eq!(get(&dir, "theme").as_deref(), Some("rose"))
            });
        });
        assert_eq!(get(&dir, "theme").as_deref(), Some("ember"));
    }
}
