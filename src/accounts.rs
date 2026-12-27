use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde_json::{json, Map, Value};

use crate::userdata;

pub const FILE_NAME: &str = "accounts.dat";
const MAX_NAME_CHARS: usize = 32;
const MAX_EMAIL_CHARS: usize = 254;
const MAX_PASSWORD_CHARS: usize = 1024;
const MAX_VENCORD_BYTES: usize = 1024 * 1024;
const LOCK_RETRY_DELAY: Duration = Duration::from_millis(20);
/// Five seconds, as a busy PC can take a while to write the list. The wait is normally none.
const LOCK_RETRIES: u32 = 250;

#[derive(Clone, Debug, PartialEq)]
pub struct Account {
    pub id: String,
    pub name: String,
    pub email: String,
    pub password: String,
}

#[derive(Debug, PartialEq)]
pub enum Request {
    List,
    Add {
        name: String,
        email: String,
        password: String,
    },
    Remove {
        id: String,
    },
    Switch {
        id: String,
        /// Vencord's settings, which signing out would otherwise clear.
        vencord: Option<String>,
    },
    LoginPage,
}

pub fn parse_request(msg: &str) -> Option<Request> {
    let v: Value = serde_json::from_str(msg).ok()?;
    let field = |key: &str| v.get(key).and_then(Value::as_str).map(str::to_owned);
    match v.get("op")?.as_str()? {
        "list" => Some(Request::List),
        "add" => Some(Request::Add {
            name: field("name")?,
            email: field("email")?,
            password: field("password")?,
        }),
        "remove" => Some(Request::Remove { id: field("id")? }),
        "switch" => Some(Request::Switch {
            id: field("id")?,
            vencord: field("vencord").filter(|text| {
                text.len() <= MAX_VENCORD_BYTES
                    && serde_json::from_str::<Map<String, Value>>(text).is_ok()
            }),
        }),
        "login-page" => Some(Request::LoginPage),
        _ => None,
    }
}

pub fn add(
    accounts: &mut Vec<Account>,
    name: &str,
    email: &str,
    password: &str,
) -> Result<String, &'static str> {
    let name = name.trim();
    let email = email.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME_CHARS {
        return Err("Name must be 1 to 32 characters.");
    }
    if email.is_empty() || email.chars().count() > MAX_EMAIL_CHARS || !email.contains('@') {
        return Err("Enter the email address for this account.");
    }
    if password.is_empty() || password.chars().count() > MAX_PASSWORD_CHARS {
        return Err("Enter the password for this account.");
    }
    if let Some(existing) = accounts
        .iter_mut()
        .find(|a| a.email.eq_ignore_ascii_case(email))
    {
        existing.name = name.to_owned();
        existing.email = email.to_owned();
        existing.password = password.to_owned();
        return Ok(existing.id.clone());
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let id = format!("{nanos:x}-{}", accounts.len());
    accounts.push(Account {
        id: id.clone(),
        name: name.to_owned(),
        email: email.to_owned(),
        password: password.to_owned(),
    });
    Ok(id)
}

pub fn remove(accounts: &mut Vec<Account>, id: &str) -> bool {
    let before = accounts.len();
    accounts.retain(|a| a.id != id);
    accounts.len() != before
}

pub fn public_json(accounts: &[Account]) -> String {
    let list: Vec<Value> = accounts
        .iter()
        .map(|a| json!({ "id": a.id, "name": a.name, "email": a.email }))
        .collect();
    Value::Array(list).to_string()
}

/// The list with its passwords. Only ever encrypt this, never write it as it is.
pub fn to_plain_json(accounts: &[Account]) -> String {
    let list: Vec<Value> = accounts
        .iter()
        .map(|a| json!({ "id": a.id, "name": a.name, "email": a.email, "password": a.password }))
        .collect();
    Value::Array(list).to_string()
}

pub fn from_plain_json(plain: &[u8]) -> Option<Vec<Account>> {
    let Ok(Value::Array(items)) = serde_json::from_slice::<Value>(plain) else {
        return None;
    };
    let accounts = items
        .iter()
        .filter_map(|item| {
            let field = |key: &str| Some(item.get(key)?.as_str()?.to_owned());
            Some(Account {
                id: field("id")?,
                name: field("name")?,
                email: field("email")?,
                password: field("password")?,
            })
        })
        .collect();
    Some(accounts)
}

fn decode(blob: &[u8]) -> Option<Vec<Account>> {
    from_plain_json(&dpapi::unprotect(blob)?)
}

#[derive(Debug)]
pub enum LoadError {
    /// The file opens but cannot be decrypted or understood. `backup` is a copy of it.
    Damaged { backup: PathBuf },
    /// The file could not be read, or a damaged one could not be copied.
    Unreadable(io::Error),
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Damaged { backup } => write!(
                f,
                "The saved accounts file is damaged or belongs to another Windows user. A copy was kept as {}.",
                backup.display()
            ),
            Self::Unreadable(e) => e.fmt(f),
        }
    }
}

/// Copies a damaged file beside itself, under a name no earlier copy has.
fn keep_copy(path: &Path, blob: &[u8]) -> io::Result<PathBuf> {
    for number in 0..100 {
        let copy = match number {
            0 => path.with_extension("bak"),
            _ => path.with_extension(format!("bak{number}")),
        };
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&copy)
        {
            Ok(mut file) => {
                if let Err(e) = file.write_all(blob).and_then(|()| file.sync_all()) {
                    drop(file);
                    let _ = fs::remove_file(&copy);
                    return Err(e);
                }
                return Ok(copy);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                if fs::read(&copy).is_ok_and(|kept| kept == blob) {
                    return Ok(copy);
                }
            }
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other("too many copies of damaged account files"))
}

/// A missing file is an empty list. A file that cannot be read or decrypted is an error,
/// never an empty list.
pub fn load(path: &Path) -> Result<Vec<Account>, LoadError> {
    let blob = match fs::read(path) {
        Ok(blob) => blob,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(LoadError::Unreadable(e)),
    };
    if let Some(accounts) = decode(&blob) {
        return Ok(accounts);
    }
    // Keep the undecodable file, so the next save does not destroy it.
    let backup = keep_copy(path, &blob).map_err(LoadError::Unreadable)?;
    Err(LoadError::Damaged { backup })
}

/// Held while the list changes, so two running copies cannot overwrite each other.
fn lock(path: &Path) -> io::Result<fs::File> {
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

/// Changes the list that is on disk now, not a copy read earlier, and returns the new list.
pub fn update(
    path: &Path,
    change: impl FnOnce(&mut Vec<Account>) -> Result<(), String>,
) -> Result<Vec<Account>, String> {
    let failed = |e: io::Error| format!("Could not save the account list: {e}");
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(failed)?;
    }
    let _lock = lock(path).map_err(failed)?;
    let mut accounts = match load(path) {
        Ok(accounts) => accounts,
        // A copy of the damaged file is kept, so a new list can be started.
        Err(LoadError::Damaged { .. }) => Vec::new(),
        Err(LoadError::Unreadable(e)) => return Err(failed(e)),
    };
    change(&mut accounts)?;
    save(path, &accounts).map_err(failed)?;
    Ok(accounts)
}

fn save(path: &Path, accounts: &[Account]) -> io::Result<()> {
    let blob = dpapi::protect(to_plain_json(accounts).as_bytes())
        .ok_or_else(|| io::Error::other("could not encrypt the account list"))?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    userdata::replace_file(path, &path.with_extension("tmp"), &blob)
}

#[cfg(windows)]
mod dpapi {
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{
            CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
        },
    };

    pub fn protect(data: &[u8]) -> Option<Vec<u8>> {
        run(data, true)
    }

    pub fn unprotect(data: &[u8]) -> Option<Vec<u8>> {
        run(data, false)
    }

    fn run(data: &[u8], protect: bool) -> Option<Vec<u8>> {
        let input = CRYPT_INTEGER_BLOB {
            cbData: u32::try_from(data.len()).ok()?,
            pbData: data.as_ptr() as *mut u8,
        };
        let mut output = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: std::ptr::null_mut(),
        };
        let ok = unsafe {
            if protect {
                CryptProtectData(
                    &input,
                    std::ptr::null(),
                    std::ptr::null(),
                    std::ptr::null(),
                    std::ptr::null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut output,
                )
            } else {
                CryptUnprotectData(
                    &input,
                    std::ptr::null_mut(),
                    std::ptr::null(),
                    std::ptr::null(),
                    std::ptr::null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut output,
                )
            }
        };
        if ok == 0 || output.pbData.is_null() {
            return None;
        }
        let bytes =
            unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) }.to_vec();
        unsafe { LocalFree(output.pbData.cast()) };
        Some(bytes)
    }
}

#[cfg(not(windows))]
mod dpapi {
    pub fn protect(_: &[u8]) -> Option<Vec<u8>> {
        None
    }

    pub fn unprotect(_: &[u8]) -> Option<Vec<u8>> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_known_requests_only() {
        assert_eq!(parse_request(r#"{"op":"list"}"#), Some(Request::List));
        assert_eq!(
            parse_request(r#"{"op":"login-page"}"#),
            Some(Request::LoginPage)
        );
        assert_eq!(
            parse_request(r#"{"op":"remove","id":"a"}"#),
            Some(Request::Remove { id: "a".into() })
        );
        assert_eq!(
            parse_request(r#"{"op":"switch","id":"a"}"#),
            Some(Request::Switch {
                id: "a".into(),
                vencord: None
            })
        );
        assert_eq!(parse_request(r#"{"op":"add","name":"x"}"#), None);
        assert_eq!(parse_request(r#"{"op":"exec"}"#), None);
        assert_eq!(parse_request("drag"), None);
        assert_eq!(parse_request("theme:ember"), None);
    }

    #[test]
    fn add_validates_fields() {
        let mut list = Vec::new();
        assert!(add(&mut list, "  ", "a@b.c", "pw").is_err());
        assert!(add(&mut list, &"x".repeat(33), "a@b.c", "pw").is_err());
        assert!(add(&mut list, "main", "not-an-email", "pw").is_err());
        assert!(add(&mut list, "main", "a@b.c", "").is_err());
        assert!(list.is_empty());
        assert!(add(&mut list, "main", "a@b.c", "pw").is_ok());
        assert_eq!(list.len(), 1);
    }

    #[test]
    fn same_email_updates_instead_of_duplicating() {
        let mut list = Vec::new();
        let first = add(&mut list, "one", "a@b.c", "old").unwrap();
        let again = add(&mut list, "renamed", "A@B.C", "new").unwrap();
        assert_eq!(first, again);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "renamed");
        assert_eq!(list[0].password, "new");
    }

    #[test]
    fn public_list_never_includes_passwords() {
        let mut list = Vec::new();
        add(&mut list, "main", "a@b.c", "hunter2-secret").unwrap();
        let json = public_json(&list);
        assert!(json.contains("main"));
        assert!(json.contains("a@b.c"));
        assert!(!json.contains("hunter2-secret"));
    }

    #[test]
    fn remove_by_id() {
        let mut list = Vec::new();
        let id = add(&mut list, "main", "a@b.c", "pw").unwrap();
        assert!(!remove(&mut list, "missing"));
        assert!(remove(&mut list, &id));
        assert!(list.is_empty());
    }

    #[test]
    fn only_a_json_object_is_kept_as_vencord_settings() {
        let kept = |vencord: &str| {
            let request = json!({ "op": "switch", "id": "a", "vencord": vencord }).to_string();
            match parse_request(&request) {
                Some(Request::Switch { vencord, .. }) => vencord,
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(
            kept(r#"{"plugins":{}}"#).as_deref(),
            Some(r#"{"plugins":{}}"#)
        );
        assert_eq!(kept("[1]"), None);
        assert_eq!(kept("alert(1)"), None);
    }

    #[cfg(windows)]
    fn scratch_file(test: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("nebula-acc-{}-{test}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir.join(FILE_NAME)
    }

    #[cfg(windows)]
    #[test]
    fn copies_running_side_by_side_keep_each_others_accounts() {
        let path = scratch_file("two");
        let threads: Vec<_> = (0..8)
            .map(|n| {
                let path = path.clone();
                thread::spawn(move || {
                    update(&path, |list| {
                        add(list, "x", &format!("{n}@b.c"), "pw")?;
                        Ok(())
                    })
                    .unwrap();
                })
            })
            .collect();
        for thread in threads {
            thread.join().unwrap();
        }
        assert_eq!(load(&path).unwrap().len(), 8);
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[cfg(windows)]
    #[test]
    fn an_unreadable_list_is_never_replaced_by_an_empty_one() {
        use std::os::windows::fs::OpenOptionsExt;
        let path = scratch_file("busy");
        update(&path, |list| {
            add(list, "x", "a@b.c", "pw")
                .map(|_| ())
                .map_err(Into::into)
        })
        .unwrap();
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&path)
            .unwrap();
        assert!(load(&path).is_err());
        assert!(update(&path, |_| Ok(())).is_err());
        drop(held);
        assert_eq!(load(&path).unwrap().len(), 1);

        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[cfg(windows)]
    #[test]
    fn damaged_files_are_reported_and_every_copy_is_kept() {
        let path = scratch_file("damaged");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        assert!(load(&path).unwrap().is_empty());
        let kept = |name: &str| fs::read(path.with_extension(name)).ok();

        fs::write(&path, "first").unwrap();
        for _ in 0..2 {
            assert!(matches!(load(&path), Err(LoadError::Damaged { .. })));
        }
        assert_eq!(kept("bak").as_deref(), Some(&b"first"[..]));
        assert_eq!(kept("bak1"), None);

        fs::write(&path, "second").unwrap();
        let list = update(&path, |list| {
            add(list, "x", "a@b.c", "pw")?;
            Ok(())
        })
        .unwrap();
        assert_eq!(load(&path).unwrap(), list);
        assert_eq!(kept("bak").as_deref(), Some(&b"first"[..]));
        assert_eq!(kept("bak1").as_deref(), Some(&b"second"[..]));
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[cfg(windows)]
    #[test]
    fn stored_file_round_trips_and_is_not_plain_text() {
        let dir = std::env::temp_dir().join(format!("nebula-test-{}", std::process::id()));
        let path = dir.join(FILE_NAME);
        let mut list = Vec::new();
        add(&mut list, "main", "a@b.c", "hunter2-secret").unwrap();
        save(&path, &list).unwrap();

        let raw = fs::read(&path).unwrap();
        assert!(!String::from_utf8_lossy(&raw).contains("hunter2-secret"));
        assert_eq!(load(&path).unwrap(), list);

        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn an_empty_file_is_damaged_rather_than_an_empty_list() {
        let path = scratch_file("empty");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "").unwrap();
        let error = load(&path).unwrap_err();
        assert!(matches!(&error, LoadError::Damaged { backup } if backup.is_file()));
        assert!(error.to_string().contains("accounts.bak"), "{error}");
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[cfg(windows)]
    #[test]
    fn a_damaged_file_that_cannot_be_copied_is_left_alone() {
        let path = scratch_file("full");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "damaged").unwrap();
        fs::write(path.with_extension("bak"), "other").unwrap();
        for number in 1..100 {
            fs::write(path.with_extension(format!("bak{number}")), "other").unwrap();
        }
        assert!(matches!(load(&path), Err(LoadError::Unreadable(_))));
        assert!(update(&path, |_| panic!("the list was changed")).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"damaged");
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[cfg(windows)]
    #[test]
    fn a_refused_change_keeps_the_damaged_file() {
        let path = scratch_file("refused");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "damaged").unwrap();
        assert!(update(&path, |_| Err("no".into())).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"damaged");
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }
}
