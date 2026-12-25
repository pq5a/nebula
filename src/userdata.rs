use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    sync::Mutex,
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

static LOCK: Mutex<()> = Mutex::new(());

fn path(data_dir: &Path) -> PathBuf {
    data_dir.join(FILE_NAME)
}

fn parse(text: &str) -> BTreeMap<String, String> {
    // Notepad and PowerShell may start a hand-written file with a byte order mark.
    text.trim_start_matches('\u{feff}')
        .lines()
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
            clean(&fs::read_to_string(&old).unwrap_or_default())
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
    match fs::read_to_string(path(data_dir)) {
        Ok(text) => Ok(parse(&text)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(migrate(data_dir)),
        Err(e) => Err(e),
    }
}

fn write_all(data_dir: &Path, map: &BTreeMap<String, String>) -> io::Result<()> {
    let text: String = map.iter().map(|(k, v)| format!("{k}={v}\n")).collect();
    let tmp = data_dir.join(format!("{FILE_NAME}.tmp"));
    fs::write(&tmp, text)?;
    fs::rename(&tmp, path(data_dir))
}

fn update(data_dir: &Path, change: impl FnOnce(&mut BTreeMap<String, String>)) -> io::Result<()> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    fs::create_dir_all(data_dir)?;
    let mut map = load(data_dir)?;
    change(&mut map);
    write_all(data_dir, &map)
}

pub fn get(data_dir: &Path, key: &str) -> Option<String> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    load(data_dir).ok()?.remove(key)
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
        let map = parse("\u{feff}no-vencord=yes\r\n");
        assert_eq!(map.get("no-vencord").map(String::as_str), Some("yes"));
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
