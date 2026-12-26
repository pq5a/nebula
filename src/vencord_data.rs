//! A copy of what Vencord saved: settings, QuickCSS, themes and plugin data.
//!
//! Vencord keeps those in the browser profile, which can lose them: signing out clears it, and
//! the newest changes may not be written yet when an update restarts Nebula.

use std::{fs, io, path::Path};

use serde_json::Value;

use crate::userdata;

const FILE_NAME: &str = "vencord-data.json";
const SCRIPT: &str = include_str!("vencord_data.js");
const MAX_BYTES: usize = 32 * 1024 * 1024;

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
pub fn save(profile_dir: &Path, text: &str) -> io::Result<()> {
    if !is_valid(text) {
        return Err(io::Error::other("the page sent something else"));
    }
    fs::create_dir_all(profile_dir)?;
    let file = profile_dir.join(FILE_NAME);
    userdata::replace_file(&file, &file.with_extension("tmp"), text.as_bytes())
}

pub fn remove(profile_dir: &Path) -> io::Result<()> {
    match fs::remove_file(profile_dir.join(FILE_NAME)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// The script that puts the copy back and keeps it current. Must run before Vencord.
pub fn script(profile_dir: &Path) -> String {
    let saved = fs::read_to_string(profile_dir.join(FILE_NAME))
        .ok()
        .filter(|text| is_valid(text));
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
    fn a_saved_copy_reaches_the_next_page_and_can_be_removed() {
        let dir = scratch("round-trip");
        assert!(script(&dir).starts_with("window.__nebulaVencordSaved = null;"));
        save(&dir, COPY).unwrap();
        let expected = format!("window.__nebulaVencordSaved = {};", Value::from(COPY));
        assert!(script(&dir).starts_with(&expected));
        remove(&dir).unwrap();
        remove(&dir).unwrap();
        assert!(script(&dir).starts_with("window.__nebulaVencordSaved = null;"));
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
