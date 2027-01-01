//! The app lock: its PIN, how often a wrong one may be tried, and whether Nebula is unlocked.
//!
//! The lock keeps people at the keyboard out. It cannot stop someone who may change the files of
//! this Windows user, so the PIN is only kept as a slow hash and nothing is encrypted with it.

use std::{
    io,
    path::Path,
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use aes_gcm::aead::{rand_core::RngCore, OsRng};
use serde_json::{json, Value};
use sha2::Sha256;

use crate::{
    accounts,
    backup::{from_hex, to_hex},
    dock, prefs, themes, userdata,
};

const PIN_KEY: &str = "lock-pin";
const TRIES_KEY: &str = "lock-tries";
const ROUNDS: u32 = 600_000;
/// Any characters count, not only digits.
pub const PIN_LENGTH: std::ops::RangeInclusive<usize> = 4..=64;
/// Wrong PINs in a row before each further one has to wait.
const FREE_TRIES: u32 = 5;
const FIRST_WAIT: u64 = 30;
const LONGEST_WAIT: u64 = 300;
const READ_RETRIES: u32 = 10;
const READ_RETRY_DELAY: Duration = Duration::from_millis(50);

/// What the lock screen was opened for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    Unlock,
    Set,
    Change,
    Remove,
}

impl Mode {
    fn name(self) -> &'static str {
        match self {
            Self::Unlock => "unlock",
            Self::Set => "set",
            Self::Change => "change",
            Self::Remove => "remove",
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum Check {
    Right,
    /// Seconds until the next try counts.
    Wrong {
        wait: u64,
    },
}

/// The saved hash. The settings file can be busy for a moment, which must not open the lock.
fn saved(data_dir: &Path) -> io::Result<Option<String>> {
    let mut retries_left = READ_RETRIES;
    loop {
        match userdata::try_get(data_dir, PIN_KEY) {
            Err(_) if retries_left > 0 => {
                retries_left -= 1;
                thread::sleep(READ_RETRY_DELAY);
            }
            result => return result,
        }
    }
}

/// Whether there is a PIN. If that cannot be told, there is.
pub fn is_set(data_dir: &Path) -> bool {
    saved(data_dir).map_or(true, |saved| saved.is_some())
}

pub fn is_valid_pin(pin: &str) -> bool {
    PIN_LENGTH.contains(&pin.chars().count()) && !pin.chars().any(char::is_control)
}

fn hash(pin: &str, salt: &[u8], rounds: u32) -> [u8; 32] {
    let mut key = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<Sha256>(pin.as_bytes(), salt, rounds, &mut key);
    key
}

/// Takes a moment, so call it off the UI thread.
pub fn save_pin(data_dir: &Path, pin: &str) -> io::Result<()> {
    if !is_valid_pin(pin) {
        return Err(io::Error::other("that PIN cannot be used"));
    }
    let mut salt = [0u8; 16];
    OsRng.fill_bytes(&mut salt);
    let key = hash(pin, &salt, ROUNDS);
    let text = format!("{ROUNDS}:{}:{}", to_hex(&salt), to_hex(&key));
    userdata::set(data_dir, PIN_KEY, &text)?;
    userdata::remove(data_dir, TRIES_KEY)
}

pub fn remove_pin(data_dir: &Path) -> io::Result<()> {
    userdata::remove(data_dir, PIN_KEY)?;
    userdata::remove(data_dir, TRIES_KEY)
}

fn matches(saved: &str, pin: &str) -> bool {
    let mut parts = saved.split(':');
    let mut next = || parts.next();
    let (Some(rounds), Some(salt), Some(key)) = (next(), next(), next()) else {
        return false;
    };
    let (Ok(rounds), Some(salt), Some(key)) = (rounds.parse(), from_hex(salt), from_hex(key))
    else {
        return false;
    };
    // More rounds than Nebula ever writes would only keep it busy.
    (1..=ROUNDS).contains(&rounds) && hash(pin, &salt, rounds)[..] == key[..]
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_secs())
}

/// How many wrong PINs there were in a row, and when the last one was.
fn tries(data_dir: &Path) -> (u32, u64) {
    userdata::get(data_dir, TRIES_KEY)
        .and_then(|text| {
            let (count, at) = text.split_once(':')?;
            Some((count.parse().ok()?, at.parse().ok()?))
        })
        .unwrap_or_default()
}

fn wait_after(count: u32) -> u64 {
    match count.checked_sub(FREE_TRIES) {
        None => 0,
        Some(more) => LONGEST_WAIT.min(FIRST_WAIT << more.min(8)),
    }
}

fn wait_at(data_dir: &Path, now: u64) -> u64 {
    let (count, last) = tries(data_dir);
    // A clock that was set back must not lock the user out for years.
    let passed = now.checked_sub(last).unwrap_or(u64::MAX);
    wait_after(count).saturating_sub(passed)
}

/// Checks a PIN and counts the wrong ones. Takes a moment, so call it off the UI thread.
pub fn check(data_dir: &Path, pin: &str) -> Check {
    let wait = wait_at(data_dir, now());
    if wait > 0 {
        return Check::Wrong { wait };
    }
    if matches!(saved(data_dir), Ok(Some(saved)) if matches(&saved, pin)) {
        if tries(data_dir).0 > 0 {
            let _ = userdata::remove(data_dir, TRIES_KEY);
        }
        return Check::Right;
    }
    let count = tries(data_dir).0.saturating_add(1);
    if let Err(e) = userdata::set(data_dir, TRIES_KEY, &format!("{count}:{}", now())) {
        eprintln!("could not count a wrong PIN: {e}");
    }
    Check::Wrong {
        wait: wait_after(count),
    }
}

/// Removes the PIN together with what it kept private. The browser data is cleared separately.
pub fn reset(data_dir: &Path) -> io::Result<()> {
    match std::fs::remove_file(data_dir.join(accounts::FILE_NAME)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    userdata::remove(data_dir, dock::NOTES_KEY)?;
    remove_pin(data_dir)
}

/// What the lock screen starts with.
pub fn page_config(data_dir: &Path, mode: Mode, has_background: bool) -> Value {
    let (background, accent) = themes::colors(data_dir);
    json!({
        "mode": mode.name(),
        "bg": background,
        "accent": accent,
        "cursor": prefs::cursor(data_dir),
        "cursorPicture": prefs::cursor_picture(data_dir),
        "isStill": prefs::performance(data_dir),
        "hasBackground": has_background,
        "blur": crate::background::blur(data_dir),
        "wait": wait_at(data_dir, now()),
        "min": PIN_LENGTH.start(),
        "max": PIN_LENGTH.end(),
    })
}

/// Every open window that is unlocked keeps an object with this name, so a new window can tell
/// whether the user already entered the PIN. Windows removes it with the last of them.
#[cfg(target_os = "windows")]
mod platform {
    use std::{cell::Cell, ptr::null_mut};

    use windows_sys::Win32::{
        Foundation::{CloseHandle, HANDLE},
        System::Threading::{CreateEventW, OpenEventW, SYNCHRONIZATION_SYNCHRONIZE},
    };

    use crate::instance;

    thread_local! {
        static HELD: Cell<HANDLE> = const { Cell::new(null_mut()) };
    }

    fn wide(name: &str) -> Vec<u16> {
        format!("Local\\{name}-unlocked\0").encode_utf16().collect()
    }

    pub(super) fn hold(name: &str) -> HANDLE {
        // SAFETY: the name ends in a zero and outlives the call.
        unsafe { CreateEventW(null_mut(), 1, 0, wide(name).as_ptr()) }
    }

    pub(super) fn let_go(handle: HANDLE) {
        if !handle.is_null() {
            // SAFETY: the handle came from `hold` and is closed once.
            unsafe { CloseHandle(handle) };
        }
    }

    pub(super) fn is_held(name: &str) -> bool {
        // SAFETY: the name ends in a zero and outlives the call.
        let handle = unsafe { OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, 0, wide(name).as_ptr()) };
        let_go(handle);
        !handle.is_null()
    }

    /// Says whether this window is unlocked. Call from the main thread.
    pub fn set_unlocked(is_unlocked: bool) {
        let held = HELD.get();
        if is_unlocked == held.is_null() {
            HELD.set(if is_unlocked {
                hold(instance::name())
            } else {
                let_go(held);
                null_mut()
            });
        }
    }

    /// Whether any window is unlocked, this one included.
    pub fn is_any_unlocked() -> bool {
        is_held(instance::name())
    }
}

#[cfg(not(target_os = "windows"))]
mod platform {
    pub fn set_unlocked(_: bool) {}

    pub fn is_any_unlocked() -> bool {
        false
    }
}

pub use platform::{is_any_unlocked, set_unlocked};

#[cfg(test)]
mod tests {
    use std::{fs, path::PathBuf};

    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nebula-lock-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn only_the_right_pin_opens_it() {
        let dir = scratch("pin");
        assert!(!is_set(&dir));
        save_pin(&dir, "møon 7!").unwrap();
        assert!(is_set(&dir));
        assert_eq!(check(&dir, "møon 7"), Check::Wrong { wait: 0 });
        assert_eq!(check(&dir, "MØON 7!"), Check::Wrong { wait: 0 });
        assert_eq!(check(&dir, "møon 7!"), Check::Right);
        assert_eq!(tries(&dir).0, 0);
        remove_pin(&dir).unwrap();
        assert!(!is_set(&dir));
        assert_ne!(check(&dir, "møon 7!"), Check::Right);
    }

    #[test]
    fn the_pin_is_not_saved_as_it_is() {
        let dir = scratch("hidden");
        save_pin(&dir, "secret-pin").unwrap();
        let text = fs::read_to_string(dir.join("user-data.txt")).unwrap();
        assert!(!text.contains("secret-pin"));
        // The same PIN looks different every time.
        save_pin(&dir, "secret-pin").unwrap();
        assert_ne!(text, fs::read_to_string(dir.join("user-data.txt")).unwrap());
    }

    #[test]
    fn pins_can_have_any_length_and_characters_within_reason() {
        for good in ["1234", "abcd", "p@ss word", "月月月月", &"x".repeat(64)] {
            assert!(is_valid_pin(good), "{good}");
        }
        for bad in ["", "123", "12\n4", &"x".repeat(65)] {
            assert!(!is_valid_pin(bad), "{bad}");
        }
    }

    #[test]
    fn many_wrong_pins_have_to_wait() {
        let dir = scratch("wait");
        let waits: Vec<u64> = [1, 4, 5, 6, 7, 8, 9, 40].map(wait_after).to_vec();
        assert_eq!(waits, [0, 0, 30, 60, 120, 240, 300, 300]);

        save_pin(&dir, "1234").unwrap();
        userdata::set(&dir, TRIES_KEY, "5:1000").unwrap();
        assert_eq!(wait_at(&dir, 1000), 30);
        assert_eq!(wait_at(&dir, 1029), 1);
        assert_eq!(wait_at(&dir, 1030), 0);
        assert_eq!(wait_at(&dir, 10), 0);
        // Even the right PIN waits, or waiting would tell which one it is.
        userdata::set(&dir, TRIES_KEY, &format!("5:{}", now())).unwrap();
        assert!(matches!(check(&dir, "1234"), Check::Wrong { wait } if wait > 0));
    }

    #[test]
    fn a_damaged_pin_stays_locked() {
        let dir = scratch("damaged");
        for bad in ["", "x", "1:zz:00", "0:00:00", "4000000000:00:00"] {
            userdata::set(&dir, PIN_KEY, bad).unwrap();
            assert!(is_set(&dir), "{bad}");
            assert!(!matches(bad, "1234"), "{bad}");
        }
    }

    #[test]
    fn resetting_removes_what_was_private() {
        let dir = scratch("reset");
        save_pin(&dir, "1234").unwrap();
        fs::write(dir.join(accounts::FILE_NAME), "x").unwrap();
        userdata::set(&dir, dock::NOTES_KEY, "\"private\"").unwrap();
        userdata::set(&dir, "theme", "rose").unwrap();
        reset(&dir).unwrap();
        assert!(!is_set(&dir) && !dir.join(accounts::FILE_NAME).exists());
        assert_eq!(userdata::get(&dir, dock::NOTES_KEY), None);
        assert_eq!(userdata::get(&dir, "theme").as_deref(), Some("rose"));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_can_tell_whether_another_is_unlocked() {
        let name = format!("NebulaTest-{}", std::process::id());
        assert!(!platform::is_held(&name));
        let (first, second) = (platform::hold(&name), platform::hold(&name));
        platform::let_go(first);
        assert!(platform::is_held(&name));
        platform::let_go(second);
        assert!(!platform::is_held(&name));
    }
}
