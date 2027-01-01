//! Exporting Nebula's data to one file, and reading it back.
//!
//! Settings are readable JSON. Saved accounts hold passwords, so they are only ever written
//! encrypted with a password the user types: AES-256-GCM, key from PBKDF2-HMAC-SHA256.
//! `accounts.dat` itself cannot be exported, as only this Windows user can decrypt it.

use std::{collections::BTreeMap, fs, path::Path};

use aes_gcm::{
    aead::{rand_core::RngCore, Aead, KeyInit, OsRng},
    Aes256Gcm, Nonce,
};
use serde_json::{json, Map, Value};
use sha2::Sha256;

use crate::{
    accounts::{self, Account},
    background, dock,
    places::{self, Place},
    prefs, themes, userdata,
};

const APP: &str = "Nebula";
const FORMAT: u64 = 1;
const KEY_ROUNDS: u32 = 600_000;
const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;

type Settings = BTreeMap<String, String>;

/// Every setting that belongs in a backup. `setup-done` and `window` are about this PC, so they
/// stay out.
const KEYS: [&str; 29] = [
    "theme",
    "custom-theme",
    "throttle",
    "cursor",
    prefs::CURSOR_PICTURE_KEY,
    prefs::FONT_KEY,
    "glass",
    prefs::GLASS_LOOK_KEY,
    "wall-sides",
    "home-color",
    "home-logo",
    prefs::HOME_PICTURE_KEY,
    "dock",
    dock::SIDE_KEY,
    "dock-order",
    dock::HIDDEN_KEY,
    background::BLUR_KEY,
    "no-vencord",
    places::WEATHER_KEY,
    places::CLOCK_KEY,
    prefs::ZOOM_KEY,
    prefs::ON_TOP_KEY,
    prefs::CLOSE_TO_TRAY_KEY,
    prefs::BADGE_KEY,
    prefs::CLOCK_HOURS_KEY,
    prefs::TEMP_UNIT_KEY,
    prefs::PERFORMANCE_KEY,
    dock::NOTES_KEY,
    dock::TIMER_KEY,
];

/// What the user wrote or started, rather than a setting with a default to go back to. A backup
/// that does not mention these, such as one from an older version, leaves them alone.
const KEPT_KEYS: [&str; 2] = [dock::NOTES_KEY, dock::TIMER_KEY];

#[derive(Debug, PartialEq)]
struct Locked {
    salt: Vec<u8>,
    nonce: Vec<u8>,
    data: Vec<u8>,
}

#[derive(Debug, PartialEq)]
pub struct Backup {
    settings: Settings,
    accounts: Option<Locked>,
}

fn is_valid(key: &str, value: &str) -> bool {
    match key {
        "theme" => value == "custom" || themes::known_theme(value).is_some(),
        "custom-theme" => themes::parse_custom(value).is_some(),
        "throttle"
        | "glass"
        | "wall-sides"
        | "home-logo"
        | "dock"
        | prefs::ON_TOP_KEY
        | prefs::CLOSE_TO_TRAY_KEY
        | prefs::BADGE_KEY
        | prefs::PERFORMANCE_KEY => matches!(value, "on" | "off"),
        prefs::GLASS_LOOK_KEY => prefs::parse_glass_look(value).is_some(),
        prefs::ZOOM_KEY => prefs::parse_zoom(value).is_some(),
        prefs::CLOCK_HOURS_KEY => prefs::known_clock_hours(value).is_some(),
        prefs::TEMP_UNIT_KEY => prefs::known_temp_unit(value).is_some(),
        "cursor" => prefs::known_cursor(value).is_some(),
        prefs::CURSOR_PICTURE_KEY => prefs::is_cursor_picture(value),
        prefs::FONT_KEY => prefs::is_font(value),
        prefs::HOME_PICTURE_KEY => prefs::is_home_picture(value),
        "home-color" => prefs::known_home_color(value).is_some(),
        dock::SIDE_KEY => dock::Side::parse(value).is_some(),
        "dock-order" => dock::parse_order(value).is_some(),
        dock::HIDDEN_KEY => dock::parse_hidden(value).is_some(),
        dock::NOTES_KEY => dock::parse_notes(value).is_some(),
        dock::TIMER_KEY => dock::parse_timer(value).is_some(),
        background::BLUR_KEY => background::parse_blur(value).is_some(),
        "no-vencord" => value == "yes",
        places::WEATHER_KEY | places::CLOCK_KEY => Place::parse(value).is_some(),
        _ => false,
    }
}

pub fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn from_hex(text: &str) -> Option<Vec<u8>> {
    if !text.is_ascii() || !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).ok())
        .collect()
}

fn cipher(password: &str, salt: &[u8]) -> Aes256Gcm {
    let mut key = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<Sha256>(password.as_bytes(), salt, KEY_ROUNDS, &mut key);
    Aes256Gcm::new(&key.into())
}

fn lock(accounts: &[Account], password: &str) -> Result<Locked, String> {
    let mut salt = vec![0u8; 16];
    let mut nonce = vec![0u8; 12];
    OsRng.fill_bytes(&mut salt);
    OsRng.fill_bytes(&mut nonce);
    let data = cipher(password, &salt)
        .encrypt(
            Nonce::from_slice(&nonce),
            accounts::to_plain_json(accounts).as_bytes(),
        )
        .map_err(|_| "Could not encrypt the saved accounts.")?;
    Ok(Locked { salt, nonce, data })
}

/// Writes the backup. Accounts are left out when `password` is empty.
pub fn export(
    data_dir: &Path,
    file: &Path,
    accounts: &[Account],
    password: &str,
) -> Result<(), String> {
    let settings: Map<String, Value> = KEYS
        .iter()
        .filter_map(|key| {
            let value = userdata::get(data_dir, key)?;
            Some(((*key).to_owned(), Value::from(value)))
        })
        .collect();
    let mut backup = json!({
        "app": APP,
        "format": FORMAT,
        "version": env!("CARGO_PKG_VERSION"),
        "settings": settings,
    });
    if !accounts.is_empty() && !password.is_empty() {
        let locked = lock(accounts, password)?;
        backup["accounts"] = json!({
            "salt": to_hex(&locked.salt),
            "nonce": to_hex(&locked.nonce),
            "data": to_hex(&locked.data),
        });
    }
    let text = serde_json::to_string_pretty(&backup).map_err(|e| e.to_string())?;
    fs::write(file, text).map_err(|e| format!("Could not write the file: {e}"))
}

fn parse(text: &str) -> Result<Backup, String> {
    const NOT_OURS: &str = "That file is not a Nebula export.";
    let value: Value =
        serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| NOT_OURS)?;
    if value["app"] != APP {
        return Err(NOT_OURS.into());
    }
    if value["format"] != FORMAT {
        return Err("That export was made by a newer version of Nebula.".into());
    }
    let mut settings: Settings = value["settings"]
        .as_object()
        .ok_or(NOT_OURS)?
        .iter()
        .filter_map(|(key, value)| Some((key.clone(), value.as_str()?.to_owned())))
        .filter(|(key, value)| is_valid(key, value))
        .collect();
    let is_custom = settings.get("theme").is_some_and(|theme| theme == "custom");
    if is_custom && !settings.contains_key("custom-theme") {
        settings.remove("theme");
    }
    let accounts = match value.get("accounts") {
        None => None,
        Some(locked) => {
            let field = |key: &str| locked[key].as_str().and_then(from_hex);
            let locked = Locked {
                salt: field("salt").ok_or("The saved accounts in that file are damaged.")?,
                nonce: field("nonce")
                    .filter(|nonce| nonce.len() == 12)
                    .ok_or("The saved accounts in that file are damaged.")?,
                data: field("data").ok_or("The saved accounts in that file are damaged.")?,
            };
            Some(locked)
        }
    };
    Ok(Backup { settings, accounts })
}

pub fn read(file: &Path) -> Result<Backup, String> {
    let size = fs::metadata(file).map_err(|e| format!("Could not open the file: {e}"))?;
    if size.len() > MAX_FILE_BYTES {
        return Err("That file is not a Nebula export.".into());
    }
    let bytes = fs::read(file).map_err(|e| format!("Could not open the file: {e}"))?;
    parse(&String::from_utf8(bytes).map_err(|_| "That file is not a Nebula export.")?)
}

impl Backup {
    pub fn has_accounts(&self) -> bool {
        self.accounts.is_some()
    }

    pub fn unlock(&self, password: &str) -> Result<Vec<Account>, String> {
        let Some(locked) = &self.accounts else {
            return Ok(Vec::new());
        };
        cipher(password, &locked.salt)
            .decrypt(Nonce::from_slice(&locked.nonce), locked.data.as_slice())
            .ok()
            .and_then(|plain| accounts::from_plain_json(&plain))
            .ok_or_else(|| "That password does not open the saved accounts.".into())
    }

    /// Makes the saved settings match the backup, including ones it leaves at their default.
    /// Close the dock first, as it saves its notes and timer by itself.
    pub fn restore_settings(&self, data_dir: &Path) -> Result<(), String> {
        let keys: Vec<&str> = KEYS
            .into_iter()
            .filter(|key| !KEPT_KEYS.contains(key) || self.settings.contains_key(*key))
            .collect();
        userdata::replace(data_dir, &keys, &self.settings)
            .map_err(|e| format!("Could not save the imported settings: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("nebula-backup-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn some_accounts() -> Vec<Account> {
        let mut list = Vec::new();
        accounts::add(&mut list, "main", "a@b.c", "hunter2-secret").unwrap();
        list
    }

    #[test]
    fn everything_round_trips() {
        let (from, to) = (scratch("from"), scratch("to"));
        let file = from.join("export.json");
        for (key, value) in [
            ("theme", "ember"),
            ("dock-order", "weather,discord,time"),
            ("setup-done", "yes"),
        ] {
            userdata::set(&from, key, value).unwrap();
        }
        let list = some_accounts();
        export(&from, &file, &list, "pass").unwrap();

        // Settings the export does not mention go back to their default; this PC's stay.
        userdata::set(&to, "glass", "on").unwrap();
        userdata::set(&to, "setup-done", "here").unwrap();
        let backup = read(&file).unwrap();
        backup.restore_settings(&to).unwrap();
        assert_eq!(userdata::get(&to, "theme").as_deref(), Some("ember"));
        assert_eq!(
            userdata::get(&to, "dock-order").as_deref(),
            Some("weather,discord,time")
        );
        assert_eq!(userdata::get(&to, "glass"), None);
        assert_eq!(userdata::get(&to, "setup-done").as_deref(), Some("here"));

        assert!(backup.has_accounts());
        assert_eq!(backup.unlock("pass").unwrap(), list);
        assert!(backup.unlock("wrong").is_err());
    }

    #[test]
    fn notes_and_timer_are_only_replaced_by_others() {
        let (from, to) = (scratch("notes-from"), scratch("notes-to"));
        let file = from.join("export.json");
        let (mine, theirs) = (r#""mine""#, r#""a=b\nsecond \"line\"""#);
        let timer = r#"{"mode":"set","total":60000}"#;
        userdata::set(&to, dock::NOTES_KEY, mine).unwrap();
        userdata::set(&to, dock::TIMER_KEY, timer).unwrap();

        export(&from, &file, &[], "").unwrap();
        read(&file).unwrap().restore_settings(&to).unwrap();
        assert_eq!(userdata::get(&to, dock::NOTES_KEY).as_deref(), Some(mine));
        assert_eq!(userdata::get(&to, dock::TIMER_KEY).as_deref(), Some(timer));

        userdata::set(&from, dock::NOTES_KEY, theirs).unwrap();
        userdata::set(&from, dock::TIMER_KEY, "broken").unwrap();
        export(&from, &file, &[], "").unwrap();
        read(&file).unwrap().restore_settings(&to).unwrap();
        assert_eq!(userdata::get(&to, dock::NOTES_KEY).as_deref(), Some(theirs));
        assert_eq!(userdata::get(&to, dock::TIMER_KEY).as_deref(), Some(timer));
    }

    #[test]
    fn passwords_never_reach_the_file_in_the_clear() {
        let dir = scratch("clear");
        let file = dir.join("export.json");
        export(&dir, &file, &some_accounts(), "pass").unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert!(!text.contains("hunter2") && !text.contains("a@b.c"));

        export(&dir, &file, &some_accounts(), "").unwrap();
        assert!(!read(&file).unwrap().has_accounts());
    }

    #[test]
    fn foreign_and_damaged_files_are_refused() {
        assert!(parse("not json").is_err());
        assert!(parse("[]").is_err());
        assert!(parse(r#"{"app":"Other","format":1,"settings":{}}"#).is_err());
        assert!(parse(r#"{"app":"Nebula","format":2,"settings":{}}"#).is_err());
        assert!(
            parse(r#"{"app":"Nebula","format":1,"settings":{},"accounts":{"salt":"zz"}}"#).is_err()
        );
    }

    #[test]
    fn window_settings_are_checked() {
        let backup = parse(
            r#"{"app":"Nebula","format":1,"settings":{"zoom":"150","on-top":"on","badge":"off","clock-hours":"24","temp-unit":"f","window":"0,0,900,700,normal"}}"#,
        )
        .unwrap();
        let keys: Vec<&str> = backup.settings.keys().map(String::as_str).collect();
        assert_eq!(
            keys,
            ["badge", "clock-hours", "on-top", "temp-unit", "zoom"]
        );

        let backup = parse(
            r#"{"app":"Nebula","format":1,"settings":{"zoom":"900","on-top":"yes","close-to-tray":"1","clock-hours":"13","temp-unit":"k"}}"#,
        )
        .unwrap();
        assert!(backup.settings.is_empty());
    }

    #[test]
    fn unknown_or_bad_settings_are_dropped() {
        let backup = parse(
            r#"{"app":"Nebula","format":1,"settings":{"theme":"custom","cursor":"../evil","glass":"on","x":"y","setup-done":"no"}}"#,
        )
        .unwrap();
        let keys: Vec<&str> = backup.settings.keys().map(String::as_str).collect();
        assert_eq!(keys, ["glass"]);
    }

    #[test]
    fn each_dock_setting_is_checked_on_import() {
        let kept = |key: &str, value: Value| {
            let file = json!({ "app": APP, "format": FORMAT, "settings": { key: value } });
            parse(&file.to_string()).unwrap().settings.contains_key(key)
        };
        let notes = |length: usize| Value::from("a".repeat(length)).to_string();
        for (key, good, bad) in [
            (dock::HIDDEN_KEY, "time,+notes".into(), "+time"),
            ("dock-order", "timer,notes".into(), "timer,timer"),
            (dock::NOTES_KEY, notes(4000), "plain text"),
            (
                dock::TIMER_KEY,
                r#"{"mode":"set","total":1000}"#.to_owned(),
                r#"{"mode":"set","total":1}"#,
            ),
            (dock::SIDE_KEY, "left".into(), "top"),
            (prefs::FONT_KEY, "own:Papyrus".into(), "Papyrus"),
            (
                prefs::CURSOR_PICTURE_KEY,
                "0,0;data:image/webp;base64,AA==".into(),
                "0,0;nonsense",
            ),
            (prefs::ZOOM_KEY, "50".into(), "49"),
            (prefs::GLASS_LOOK_KEY, "0,100,200,0".into(), "0,101,200,0"),
        ] {
            assert!(kept(key, Value::from(good)), "{key}");
            assert!(!kept(key, Value::from(bad)), "{key}: {bad}");
        }
        assert!(!kept(dock::NOTES_KEY, Value::from(notes(4001))));
        // Settings are saved as text, so other kinds of JSON are not taken.
        assert!(!kept(prefs::ZOOM_KEY, Value::from(150)));
        assert!(!kept(prefs::ON_TOP_KEY, Value::from(true)));
    }

    #[test]
    fn this_pcs_window_is_neither_exported_nor_imported() {
        let (from, to) = (scratch("window-from"), scratch("window-to"));
        let file = from.join("export.json");
        userdata::set(&from, "window", "0,0,900,700,normal").unwrap();
        userdata::set(&from, prefs::ZOOM_KEY, "150").unwrap();
        export(&from, &file, &[], "").unwrap();
        assert!(!fs::read_to_string(&file).unwrap().contains("900,700"));

        userdata::set(&to, "window", "5,5,800,600,maximized").unwrap();
        userdata::set(&to, prefs::ON_TOP_KEY, "on").unwrap();
        read(&file).unwrap().restore_settings(&to).unwrap();
        assert_eq!(
            userdata::get(&to, "window").as_deref(),
            Some("5,5,800,600,maximized")
        );
        assert_eq!(userdata::get(&to, prefs::ZOOM_KEY).as_deref(), Some("150"));
        assert_eq!(userdata::get(&to, prefs::ON_TOP_KEY), None);
    }
}
