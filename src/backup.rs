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
/// Saved in the file, so raising it leaves older exports readable.
const KEY_ROUNDS: u32 = 600_000;
/// More than this would only keep Nebula busy.
const MAX_KEY_ROUNDS: u64 = 10_000_000;
/// For the password that locks the accounts in an export.
pub const MIN_PASSWORD_CHARS: usize = 8;
const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;

type Settings = BTreeMap<String, String>;

/// Every setting that belongs in a backup. What is about this PC stays out: `setup-done`, `window`
/// and the folder Nebula is installed in. So do the PIN (`lock-pin`) and its wrong tries
/// (`lock-tries`), which must never leave this PC.
const KEYS: [&str; 29] = [
    themes::THEME_KEY,
    themes::CUSTOM_KEY,
    prefs::THROTTLE_KEY,
    prefs::CURSOR_KEY,
    prefs::CURSOR_PICTURE_KEY,
    prefs::FONT_KEY,
    prefs::GLASS_KEY,
    prefs::GLASS_LOOK_KEY,
    prefs::WALL_SIDES_KEY,
    prefs::HOME_COLOR_KEY,
    prefs::HOME_LOGO_KEY,
    prefs::HOME_PICTURE_KEY,
    dock::ON_KEY,
    dock::SIDE_KEY,
    dock::ORDER_KEY,
    dock::HIDDEN_KEY,
    background::BLUR_KEY,
    prefs::NO_VENCORD_KEY,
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
    rounds: u32,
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
        themes::THEME_KEY => value == "custom" || themes::known_theme(value).is_some(),
        themes::CUSTOM_KEY => themes::parse_custom(value).is_some(),
        prefs::THROTTLE_KEY
        | prefs::GLASS_KEY
        | prefs::WALL_SIDES_KEY
        | prefs::HOME_LOGO_KEY
        | dock::ON_KEY
        | prefs::ON_TOP_KEY
        | prefs::CLOSE_TO_TRAY_KEY
        | prefs::BADGE_KEY
        | prefs::PERFORMANCE_KEY => matches!(value, "on" | "off"),
        prefs::GLASS_LOOK_KEY => prefs::parse_glass_look(value).is_some(),
        prefs::ZOOM_KEY => prefs::parse_zoom(value).is_some(),
        prefs::CLOCK_HOURS_KEY => prefs::known_clock_hours(value).is_some(),
        prefs::TEMP_UNIT_KEY => prefs::known_temp_unit(value).is_some(),
        prefs::CURSOR_KEY => prefs::known_cursor(value).is_some(),
        prefs::CURSOR_PICTURE_KEY => prefs::is_cursor_picture(value),
        prefs::FONT_KEY => prefs::is_font(value),
        prefs::HOME_PICTURE_KEY => prefs::is_home_picture(value),
        prefs::HOME_COLOR_KEY => prefs::known_home_color(value).is_some(),
        dock::SIDE_KEY => dock::Side::parse(value).is_some(),
        dock::ORDER_KEY => dock::parse_order(value).is_some(),
        dock::HIDDEN_KEY => dock::parse_hidden(value).is_some(),
        dock::NOTES_KEY => dock::parse_notes(value).is_some(),
        dock::TIMER_KEY => dock::parse_timer(value).is_some(),
        background::BLUR_KEY => background::parse_blur(value).is_some(),
        prefs::NO_VENCORD_KEY => value == "yes",
        places::WEATHER_KEY | places::CLOCK_KEY => Place::parse(value).is_some(),
        _ => false,
    }
}

pub fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn from_hex(text: &str) -> Option<Vec<u8>> {
    let is_hex = text.bytes().all(|byte| byte.is_ascii_hexdigit());
    if !is_hex || !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).ok())
        .collect()
}

fn cipher(password: &str, salt: &[u8], rounds: u32) -> Aes256Gcm {
    let mut key = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<Sha256>(password.as_bytes(), salt, rounds, &mut key);
    let cipher = Aes256Gcm::new(&key.into());
    accounts::wipe(&mut key);
    cipher
}

fn lock(accounts: &[Account], password: &str) -> Result<Locked, String> {
    let mut salt = vec![0u8; 16];
    let mut nonce = vec![0u8; 12];
    OsRng.fill_bytes(&mut salt);
    OsRng.fill_bytes(&mut nonce);
    let data = cipher(password, &salt, KEY_ROUNDS)
        .encrypt(
            Nonce::from_slice(&nonce),
            accounts::to_plain_json(accounts).as_bytes(),
        )
        .map_err(|_| "Could not encrypt the saved accounts.")?;
    Ok(Locked {
        rounds: KEY_ROUNDS,
        salt,
        nonce,
        data,
    })
}

/// Writes the backup. Accounts are left out when `password` is empty.
pub fn export(
    data_dir: &Path,
    file: &Path,
    accounts: &[Account],
    password: &str,
) -> Result<(), String> {
    // A file that cannot be read must not look like one without settings.
    let mut saved =
        userdata::read(data_dir).map_err(|e| format!("Could not read your settings: {e}"))?;
    let settings: Map<String, Value> = KEYS
        .iter()
        .filter_map(|key| Some(((*key).to_owned(), Value::from(saved.remove(*key)?))))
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
            "rounds": locked.rounds,
            "salt": to_hex(&locked.salt),
            "nonce": to_hex(&locked.nonce),
            "data": to_hex(&locked.data),
        });
    }
    let text = serde_json::to_string_pretty(&backup).map_err(|e| e.to_string())?;
    // Written beside it first, so an older export is only replaced by a whole one.
    let mut staged = file.as_os_str().to_owned();
    staged.push(".nebula-tmp");
    userdata::replace_file(file, Path::new(&staged), text.as_bytes())
        .map_err(|e| format!("Could not write the file: {e}"))
}

fn parse(text: &str) -> Result<Backup, String> {
    const NOT_OURS: &str = "That file is not a Nebula export.";
    let value: Value =
        serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| NOT_OURS)?;
    if value["app"] != APP {
        return Err(NOT_OURS.into());
    }
    match value["format"].as_u64() {
        Some(FORMAT) => {}
        Some(format) if format > FORMAT => {
            return Err("That export was made by a newer version of Nebula.".into());
        }
        _ => return Err("That export is damaged.".into()),
    }
    let mut settings: Settings = value["settings"]
        .as_object()
        .ok_or(NOT_OURS)?
        .iter()
        .filter_map(|(key, value)| Some((key.clone(), value.as_str()?.to_owned())))
        .filter(|(key, value)| is_valid(key, value))
        .collect();
    let theme = settings.get(themes::THEME_KEY);
    let is_custom = theme.is_some_and(|theme| theme == "custom");
    if is_custom && !settings.contains_key(themes::CUSTOM_KEY) {
        settings.remove(themes::THEME_KEY);
    }
    let accounts = match value.get("accounts") {
        None => None,
        Some(locked) => {
            const DAMAGED: &str = "The saved accounts in that file are damaged.";
            let field = |key: &str| locked[key].as_str().and_then(from_hex);
            // Exports from before the count was saved all used this one.
            let rounds = match locked.get("rounds") {
                None => Some(600_000),
                Some(rounds) => rounds
                    .as_u64()
                    .filter(|rounds| (1..=MAX_KEY_ROUNDS).contains(rounds))
                    .and_then(|rounds| u32::try_from(rounds).ok()),
            };
            let locked = Locked {
                rounds: rounds.ok_or(DAMAGED)?,
                salt: field("salt").ok_or(DAMAGED)?,
                nonce: field("nonce")
                    .filter(|nonce| nonce.len() == 12)
                    .ok_or(DAMAGED)?,
                data: field("data").ok_or(DAMAGED)?,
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

    /// The accounts, and how many more are in there but damaged. Takes a moment, so call it off
    /// the UI thread.
    pub fn unlock(&self, password: &str) -> Result<(Vec<Account>, usize), String> {
        let Some(locked) = &self.accounts else {
            return Ok((Vec::new(), 0));
        };
        let mut plain = cipher(password, &locked.salt, locked.rounds)
            .decrypt(Nonce::from_slice(&locked.nonce), locked.data.as_slice())
            .map_err(|_| "That password does not open the saved accounts.")?;
        let accounts = accounts::from_plain_json(&plain);
        accounts::wipe(&mut plain);
        accounts.ok_or_else(|| "The saved accounts in that file are damaged.".into())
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

    fn scratch(name: &str) -> userdata::Scratch {
        userdata::Scratch::new(&format!("backup-{name}"))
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
        assert_eq!(backup.unlock("pass").unwrap(), (list, 0));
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
    fn the_pin_is_never_exported() {
        let dir = scratch("pin");
        let file = dir.join("export.json");
        crate::lock::save_pin(&dir, "1234").unwrap();
        userdata::set(&dir, "lock-tries", "3:1000").unwrap();
        let saved = userdata::read(&dir).unwrap();
        assert!(saved.contains_key("lock-pin"));
        assert!(saved.keys().all(|key| !KEYS.contains(&key.as_str())));
        export(&dir, &file, &[], "").unwrap();
        assert!(!fs::read_to_string(&file).unwrap().contains("lock-"));
    }

    #[cfg(windows)]
    #[test]
    fn settings_that_cannot_be_read_fail_the_export() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = scratch("busy");
        let file = dir.join("export.json");
        fs::write(&file, "the last good one").unwrap();
        userdata::set(&dir, "theme", "rose").unwrap();
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(dir.join("user-data.txt"))
            .unwrap();
        assert!(export(&dir, &file, &[], "").is_err());
        drop(held);
        assert_eq!(fs::read_to_string(&file).unwrap(), "the last good one");
        export(&dir, &file, &[], "").unwrap();
        assert_eq!(read(&file).unwrap().settings["theme"], "rose");
        assert_eq!(fs::read_dir(&*dir).unwrap().count(), 3);
    }

    #[test]
    fn the_round_count_travels_with_the_accounts() {
        let plain = accounts::to_plain_json(&some_accounts());
        let data = cipher("pass", b"salt", 1000)
            .encrypt(Nonce::from_slice(&[7; 12]), plain.as_bytes())
            .unwrap();
        let file = |rounds: Value| {
            json!({ "app": APP, "format": FORMAT, "settings": {}, "accounts": {
                "rounds": rounds, "salt": to_hex(b"salt"), "nonce": to_hex(&[7; 12]),
                "data": to_hex(&data),
            } })
        };
        let backup = parse(&file(1000.into()).to_string()).unwrap();
        let (list, damaged) = backup.unlock("pass").unwrap();
        assert_eq!((&*list[0].password, damaged), ("hunter2-secret", 0));
        for bad in [json!(0), json!(MAX_KEY_ROUNDS + 1), json!("1000")] {
            assert!(parse(&file(bad).to_string()).is_err());
        }
        let mut old = file(0.into());
        old["accounts"].as_object_mut().unwrap().remove("rounds");
        let old = parse(&old.to_string()).unwrap();
        assert_eq!(old.accounts.unwrap().rounds, 600_000);
    }

    #[test]
    fn only_hex_digits_are_hex() {
        assert_eq!(from_hex("0aF1"), Some(vec![0x0a, 0xf1]));
        for bad in ["+f", "-1", "0", "0g", " 1", "é"] {
            assert_eq!(from_hex(bad), None, "{bad}");
        }
    }

    #[test]
    fn foreign_and_damaged_files_are_refused() {
        assert!(parse("not json").is_err());
        assert!(parse("[]").is_err());
        assert!(parse(r#"{"app":"Other","format":1,"settings":{}}"#).is_err());
        let newer = parse(r#"{"app":"Nebula","format":2,"settings":{}}"#).unwrap_err();
        assert!(newer.contains("newer version"));
        for format in ["", r#""format":0,"#, r#""format":"1","#] {
            let text = format!(r#"{{"app":"Nebula",{format}"settings":{{}}}}"#);
            assert_eq!(parse(&text).unwrap_err(), "That export is damaged.");
        }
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
