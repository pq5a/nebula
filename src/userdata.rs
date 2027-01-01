use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::Mutex,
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
/// Five seconds, as a busy PC can take a while to write the list. The wait is normally none.
const LOCK_RETRIES: u32 = 250;

static LOCK: Mutex<()> = Mutex::new(());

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

fn parse(text: &str) -> BTreeMap<String, String> {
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

fn migrate(data_dir: &Path) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let mut found = Vec::new();
    for (key, file, flag) in LEGACY {
        let old = data_dir.join(file);
        if !old.exists() {
            continue;
        }
        let value = if flag {
            "yes".to_owned()
        } else {
            clean(&decode(&fs::read(&old).unwrap_or_default()))
        };
        map.insert(key.to_owned(), value);
        found.push(old);
    }
    if !map.is_empty() && write_all(data_dir, &map).is_ok() {
        for old in found {
            let _ = fs::remove_file(old);
        }
    }
    map
}

fn load(data_dir: &Path) -> io::Result<BTreeMap<String, String>> {
    match fs::read(path(data_dir)) {
        Ok(bytes) => Ok(parse(&decode(&bytes))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(migrate(data_dir)),
        Err(e) => Err(e),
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
    let mut staged_file = fs::File::create(staged)?;
    staged_file.write_all(contents)?;
    staged_file.sync_all()?;
    drop(staged_file);
    fs::rename(staged, file)
}

fn write_all(data_dir: &Path, map: &BTreeMap<String, String>) -> io::Result<()> {
    let text: String = map.iter().map(|(k, v)| format!("{k}={v}\n")).collect();
    let tmp = data_dir.join(format!("{FILE_NAME}.tmp"));
    replace_file(&path(data_dir), &tmp, text.as_bytes())
}

fn update(data_dir: &Path, change: impl FnOnce(&mut BTreeMap<String, String>)) -> io::Result<()> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    fs::create_dir_all(data_dir)?;
    let _file_lock = lock(&path(data_dir))?;
    let mut map = load(data_dir)?;
    change(&mut map);
    write_all(data_dir, &map)
}

pub fn get(data_dir: &Path, key: &str) -> Option<String> {
    try_get(data_dir, key).ok()?
}

/// Like `get`, but tells a value that is missing from a file that cannot be read.
pub fn try_get(data_dir: &Path, key: &str) -> io::Result<Option<String>> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    Ok(load(data_dir)?.remove(key))
}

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
pub fn replace(
    data_dir: &Path,
    keys: &[&str],
    values: &BTreeMap<String, String>,
) -> io::Result<()> {
    update(data_dir, |map| {
        for key in keys {
            match values.get(*key) {
                Some(value) => map.insert((*key).to_owned(), clean(value)),
                None => map.remove(*key),
            };
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("nebula-userdata-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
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

        assert!(!dir.join("theme.txt").exists());
        assert!(!dir.join("no-vencord").exists());
        assert!(path(&dir).exists());
    }
}
