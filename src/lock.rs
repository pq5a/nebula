//! The app lock: its PIN, how often a wrong one may be tried, and whether Nebula is unlocked.
//!
//! The lock keeps people at the keyboard out. It cannot stop someone who may change the files of
//! this Windows user, so the PIN is only kept as a slow hash and nothing is encrypted with it.

use std::{
    collections::BTreeMap,
    io,
    path::{Path, PathBuf},
    sync::Mutex,
    thread,
    time::Duration,
};

use aes_gcm::aead::{rand_core::RngCore, OsRng};
use serde_json::{json, Value};
use sha2::Sha256;
use windows_sys::Win32::System::SystemInformation::GetTickCount64;

use crate::{
    backup::{from_hex, to_hex},
    prefs, themes, userdata,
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
const FILE_RETRIES: u32 = 10;
const FILE_RETRY_DELAY: Duration = Duration::from_millis(50);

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
    /// The saved PIN could not be read, so the one that was typed was not tried.
    Unreadable,
    /// There is no PIN any more.
    NoPin,
}

/// The settings file can be busy for a moment.
fn with_retries<T>(mut action: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    for _ in 0..FILE_RETRIES {
        match action() {
            Err(_) => thread::sleep(FILE_RETRY_DELAY),
            result => return result,
        }
    }
    action()
}

/// The saved hash. Not being able to read it must not open the lock.
fn saved(data_dir: &Path) -> io::Result<Option<String>> {
    with_retries(|| userdata::try_get(data_dir, PIN_KEY))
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
    let values = BTreeMap::from([(PIN_KEY.to_owned(), text)]);
    userdata::replace(data_dir, &[PIN_KEY, TRIES_KEY], &values)
}

pub fn remove_pin(data_dir: &Path) -> io::Result<()> {
    userdata::replace(data_dir, &[PIN_KEY, TRIES_KEY], &BTreeMap::new())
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

/// Seconds since Windows started, asleep or not. The clock would not do, as it can be set.
fn now() -> u64 {
    // SAFETY: this only reads a counter.
    unsafe { GetTickCount64() / 1000 }
}

/// How many wrong PINs there were in a row, and when the last one was.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Tries {
    count: u32,
    last: u64,
}

/// Wrong PINs that could not be saved, by data folder. A full disk must not allow endless tries.
static UNSAVED: Mutex<BTreeMap<PathBuf, Tries>> = Mutex::new(BTreeMap::new());

fn unsaved(data_dir: &Path) -> Tries {
    let list = UNSAVED.lock().unwrap_or_else(|e| e.into_inner());
    list.get(data_dir).copied().unwrap_or_default()
}

fn set_unsaved(data_dir: &Path, tries: Option<Tries>) {
    let mut list = UNSAVED.lock().unwrap_or_else(|e| e.into_inner());
    match tries {
        Some(tries) => list.insert(data_dir.to_path_buf(), tries),
        None => list.remove(data_dir),
    };
}

impl Tries {
    fn parse(text: Option<&str>) -> Self {
        text.and_then(|text| {
            let (count, last) = text.split_once(':')?;
            Some(Self {
                count: count.parse().ok()?,
                last: last.parse().ok()?,
            })
        })
        .unwrap_or_default()
    }

    /// The ones that were saved and the ones that could not be.
    fn of(data_dir: &Path, saved: Option<&str>) -> Self {
        let (saved, unsaved) = (Self::parse(saved), unsaved(data_dir));
        if unsaved.count > saved.count {
            unsaved
        } else {
            saved
        }
    }

    /// Seconds until the next try counts.
    fn wait_at(self, now: u64) -> u64 {
        // A last try that seems to be still to come was before Windows started again, or was
        // saved by an older version, which used the clock. It was at least this long ago.
        let passed = now.checked_sub(self.last).unwrap_or(now);
        wait_after(self.count).saturating_sub(passed)
    }

    /// Counts one more, unless it is too soon for that.
    fn add(self, now: u64) -> Result<Self, u64> {
        match self.wait_at(now) {
            0 => Ok(Self {
                count: self.count.saturating_add(1),
                last: now,
            }),
            wait => Err(wait),
        }
    }
}

fn wait_after(count: u32) -> u64 {
    match count.checked_sub(FREE_TRIES) {
        None => 0,
        Some(more) => LONGEST_WAIT.min(FIRST_WAIT << more.min(8)),
    }
}

fn wait_at(data_dir: &Path, now: u64) -> u64 {
    Tries::of(data_dir, userdata::get(data_dir, TRIES_KEY).as_deref()).wait_at(now)
}

/// Counts a try as wrong before its PIN is looked at, so that several windows cannot each try one
/// at the same moment. Returns how long to wait if it may not be tried yet.
fn count_try(data_dir: &Path, now: u64) -> Result<Tries, u64> {
    let counted = userdata::update(data_dir, |map| {
        let tries = Tries::of(data_dir, map.get(TRIES_KEY).map(String::as_str)).add(now)?;
        let text = format!("{}:{}", tries.count, tries.last);
        map.insert(TRIES_KEY.to_owned(), text);
        Ok(tries)
    });
    match counted {
        Ok(result) => {
            if result.is_ok() {
                set_unsaved(data_dir, None);
            }
            result
        }
        Err(e) => {
            eprintln!("could not save that a PIN was tried: {e}");
            let saved = userdata::get(data_dir, TRIES_KEY);
            let tries = Tries::of(data_dir, saved.as_deref()).add(now)?;
            set_unsaved(data_dir, Some(tries));
            Ok(tries)
        }
    }
}

/// Checks a PIN and counts the wrong ones. Takes a moment, so call it off the UI thread.
pub fn check(data_dir: &Path, pin: &str) -> Check {
    check_at(data_dir, pin, now())
}

fn check_at(data_dir: &Path, pin: &str, now: u64) -> Check {
    let saved = match saved(data_dir) {
        Ok(Some(saved)) => saved,
        Ok(None) => return Check::NoPin,
        Err(e) => {
            eprintln!("could not read the PIN: {e}");
            return Check::Unreadable;
        }
    };
    let tries = match count_try(data_dir, now) {
        Ok(tries) => tries,
        Err(wait) => return Check::Wrong { wait },
    };
    if !matches(&saved, pin) {
        return Check::Wrong {
            wait: wait_after(tries.count),
        };
    }
    set_unsaved(data_dir, None);
    if let Err(e) = with_retries(|| userdata::remove(data_dir, TRIES_KEY)) {
        eprintln!("could not forget the wrong PINs: {e}");
    }
    Check::Right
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

pub use platform::{is_any_unlocked, set_unlocked};

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn scratch(name: &str) -> userdata::Scratch {
        userdata::Scratch::new(&format!("lock-{name}"))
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
        assert_eq!(userdata::get(&dir, TRIES_KEY), None);
        remove_pin(&dir).unwrap();
        assert!(!is_set(&dir));
        assert_eq!(check(&dir, "møon 7!"), Check::NoPin);
        assert_eq!(userdata::get(&dir, TRIES_KEY), None);
    }

    #[test]
    fn wrong_pins_are_counted_and_then_have_to_wait() {
        let dir = scratch("count");
        save_pin(&dir, "1234").unwrap();
        for count in 1..=4 {
            assert_eq!(check_at(&dir, "0000", 1000), Check::Wrong { wait: 0 });
            let saved = userdata::get(&dir, TRIES_KEY);
            assert_eq!(saved, Some(format!("{count}:1000")));
        }
        assert_eq!(check_at(&dir, "0000", 1000), Check::Wrong { wait: 30 });
        // Trying too early counts as nothing, and even the right PIN has to wait.
        assert_eq!(check_at(&dir, "1234", 1010), Check::Wrong { wait: 20 });
        assert_eq!(
            userdata::get(&dir, TRIES_KEY).as_deref(),
            Some("5:1000"),
            "a try that was not allowed"
        );
        assert_eq!(check_at(&dir, "0000", 1030), Check::Wrong { wait: 60 });
        assert_eq!(check_at(&dir, "1234", 1090), Check::Right);
        assert_eq!(userdata::get(&dir, TRIES_KEY), None);
    }

    #[test]
    fn several_windows_share_the_free_tries() {
        let dir = scratch("windows");
        save_pin(&dir, "1234").unwrap();
        let windows: Vec<_> = (0..8)
            .map(|_| {
                let dir = dir.to_path_buf();
                thread::spawn(move || count_try(&dir, 1000).is_ok())
            })
            .collect();
        let allowed = windows.into_iter().filter_map(|w| w.join().ok());
        assert_eq!(allowed.filter(|is_allowed| *is_allowed).count(), 5);
    }

    #[test]
    fn tries_that_cannot_be_saved_still_count() {
        let dir = scratch("full");
        save_pin(&dir, "1234").unwrap();
        // Nothing can be written over a folder.
        let staged = dir.join("user-data.txt.tmp");
        fs::create_dir(&staged).unwrap();
        for _ in 0..4 {
            assert_eq!(check_at(&dir, "0000", 1000), Check::Wrong { wait: 0 });
        }
        assert_eq!(check_at(&dir, "0000", 1000), Check::Wrong { wait: 30 });
        assert_eq!(check_at(&dir, "1234", 1000), Check::Wrong { wait: 30 });
        // Once the disk has room again, they are saved with the next one.
        fs::remove_dir(&staged).unwrap();
        assert_eq!(check_at(&dir, "0000", 1030), Check::Wrong { wait: 60 });
        assert_eq!(userdata::get(&dir, TRIES_KEY).as_deref(), Some("6:1030"));
        // The right PIN must work without room on the disk.
        fs::create_dir(&staged).unwrap();
        assert_eq!(check_at(&dir, "1234", 1090), Check::Right);
    }

    #[test]
    fn a_pin_that_cannot_be_read_is_not_counted_as_wrong() {
        let dir = scratch("unreadable");
        fs::create_dir(dir.join("user-data.txt")).unwrap();
        assert!(is_set(&dir));
        assert_eq!(check(&dir, "1234"), Check::Unreadable);
        assert_eq!(unsaved(&dir), Tries::default());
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
        // Windows was started again ten seconds ago.
        assert_eq!(wait_at(&dir, 10), 20);
        // Saved by an older version, with the time of the clock.
        userdata::set(&dir, TRIES_KEY, "5:1790000000").unwrap();
        assert_eq!(wait_at(&dir, 1000), 0);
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
