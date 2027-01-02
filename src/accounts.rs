use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use serde_json::{json, Value};

use crate::userdata;

pub const FILE_NAME: &str = "accounts.dat";
const MAX_NAME_CHARS: usize = 32;
const MAX_EMAIL_CHARS: usize = 254;
const MAX_PASSWORD_CHARS: usize = 1024;

/// Overwrites what is no longer needed in a way the compiler keeps.
pub fn wipe(bytes: &mut [u8]) {
    for byte in bytes {
        // SAFETY: a plain reference to one byte.
        unsafe { std::ptr::write_volatile(byte, 0) };
    }
}

/// A password, or text that holds some. It is never printed, and wiped once it is let go of.
#[derive(Clone, PartialEq)]
pub struct Secret(String);

impl Secret {
    pub fn new(text: String) -> Self {
        Self(text)
    }
}

impl std::ops::Deref for Secret {
    type Target = str;

    fn deref(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret")
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        wipe(&mut std::mem::take(&mut self.0).into_bytes());
    }
}

/// A saved account with its password. Only read where the password is needed.
#[derive(Clone, Debug, PartialEq)]
pub struct Account {
    pub id: String,
    pub name: String,
    pub email: String,
    pub password: Secret,
}

/// What Nebula remembers about a saved account while it runs.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub email: String,
}

/// What the accounts menu in Discord's page may ask for. It never sends a password.
#[derive(Debug, PartialEq)]
pub enum Request {
    List {
        /// Who is signed in, as far as the page knows.
        email: String,
    },
    Add,
    Remove {
        id: String,
    },
    Switch {
        id: String,
    },
    LoginPage,
}

pub fn parse_request(msg: &str) -> Option<Request> {
    let v: Value = serde_json::from_str(msg).ok()?;
    let field = |key: &str| v.get(key).and_then(Value::as_str).map(str::to_owned);
    match v.get("op")?.as_str()? {
        "list" => Some(Request::List {
            email: field("email").unwrap_or_default(),
        }),
        "add" => Some(Request::Add),
        "remove" => Some(Request::Remove { id: field("id")? }),
        "switch" => Some(Request::Switch { id: field("id")? }),
        "login-page" => Some(Request::LoginPage),
        _ => None,
    }
}

/// Adds an account, or changes the one with the same email.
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
        existing.password = Secret::new(password.to_owned());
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
        password: Secret::new(password.to_owned()),
    });
    Ok(id)
}

pub fn remove(accounts: &mut Vec<Account>, id: &str) -> bool {
    let before = accounts.len();
    accounts.retain(|a| a.id != id);
    accounts.len() != before
}

/// How an import went.
#[derive(Debug, Default, PartialEq)]
pub struct Merged {
    pub added: usize,
    /// Accounts that were saved here already, which stay as they are.
    pub kept: usize,
    /// Accounts that are incomplete.
    pub refused: usize,
}

impl Merged {
    /// The status shown after an import.
    pub fn text(&self) -> String {
        let mut text = "Imported.".to_owned();
        match self.kept {
            0 => {}
            1 => text += " 1 account was already saved here and was not changed.",
            n => text += &format!(" {n} accounts were already saved here and were not changed."),
        }
        match self.refused {
            0 => {}
            1 => text += " 1 account in the file is damaged and was left out.",
            n => text += &format!(" {n} accounts in the file are damaged and were left out."),
        }
        text
    }
}

/// Adds the imported accounts that are not in the list yet.
pub fn merge(accounts: &mut Vec<Account>, imported: &[Account]) -> Merged {
    let mut merged = Merged::default();
    for new in imported {
        let is_known = accounts
            .iter()
            .any(|a| a.email.eq_ignore_ascii_case(new.email.trim()));
        if is_known {
            merged.kept += 1;
        } else if add(accounts, &new.name, &new.email, &new.password).is_ok() {
            merged.added += 1;
        } else {
            merged.refused += 1;
        }
    }
    merged
}

fn entries(accounts: &[Account]) -> Vec<Entry> {
    accounts
        .iter()
        .map(|a| Entry {
            id: a.id.clone(),
            name: a.name.clone(),
            email: a.email.clone(),
        })
        .collect()
}

/// Enough to recognise an address by, like `j***@example.com`.
fn mask_email(email: &str) -> String {
    let (name, domain) = email.rsplit_once('@').unwrap_or((email, ""));
    let first: String = name.chars().take(1).collect();
    format!("{first}***@{domain}")
}

/// The list as Discord's page gets it. `signed_in` is the email of the account in use.
pub fn public_json(accounts: &[Entry], signed_in: &str) -> Value {
    let signed_in = signed_in.trim();
    accounts
        .iter()
        .map(|a| {
            json!({
                "id": a.id,
                "name": a.name,
                "email": mask_email(&a.email),
                "isCurrent": !signed_in.is_empty() && a.email.eq_ignore_ascii_case(signed_in),
            })
        })
        .collect()
}

/// Writes objects of texts as JSON. The buffer is made large enough at once, as growing it
/// would leave parts of the passwords behind.
fn write_json(objects: &[Vec<(&str, &str)>]) -> Vec<u8> {
    let length = |object: &Vec<(&str, &str)>| -> usize {
        // No byte takes more than six in JSON.
        let fields = object
            .iter()
            .map(|(key, value)| (key.len() + value.len()) * 6 + 6);
        fields.sum::<usize>() + 3
    };
    let mut json = Vec::with_capacity(objects.iter().map(length).sum());
    for (n, object) in objects.iter().enumerate() {
        if n > 0 {
            json.push(b',');
        }
        json.push(b'{');
        for (n, (key, value)) in object.iter().enumerate() {
            if n > 0 {
                json.push(b',');
            }
            // Writing text to a buffer cannot fail.
            let _ = serde_json::to_writer(&mut json, key);
            json.push(b':');
            let _ = serde_json::to_writer(&mut json, value);
        }
        json.push(b'}');
    }
    json
}

fn into_secret(json: Vec<u8>) -> Secret {
    Secret::new(String::from_utf8(json).unwrap_or_default())
}

/// The list with its passwords. Only ever encrypt this, never write it as it is.
pub fn to_plain_json(accounts: &[Account]) -> Secret {
    let objects: Vec<_> = accounts
        .iter()
        .map(|a| {
            vec![
                ("id", a.id.as_str()),
                ("name", a.name.as_str()),
                ("email", a.email.as_str()),
                ("password", &*a.password),
            ]
        })
        .collect();
    let objects = into_secret(write_json(&objects));
    let mut list = String::with_capacity(objects.len() + 2);
    list.push('[');
    list.push_str(&objects);
    list.push(']');
    Secret::new(list)
}

/// The script that hands an account to Discord's login page.
pub fn login_script(account: &Account) -> Secret {
    const START: &str = "window.__nebulaFill(";
    let login = into_secret(write_json(&[vec![
        ("email", account.email.as_str()),
        ("password", &*account.password),
    ]]));
    let mut script = String::with_capacity(START.len() + login.len() + 2);
    script.push_str(START);
    script.push_str(&login);
    script.push_str(");");
    Secret::new(script)
}

/// Reads the list, and counts the entries in it that are damaged.
pub fn from_plain_json(plain: &[u8]) -> Option<(Vec<Account>, usize)> {
    let items: Vec<Value> = serde_json::from_slice(plain).ok()?;
    let count = items.len();
    let accounts: Vec<Account> = items
        .into_iter()
        .filter_map(|mut item| {
            // Moved out rather than copied.
            let password = match item.get_mut("password")?.take() {
                Value::String(password) => Secret::new(password),
                _ => return None,
            };
            let field = |key: &str| Some(item.get(key)?.as_str()?.to_owned());
            Some(Account {
                id: field("id")?,
                name: field("name")?,
                email: field("email")?,
                password,
            })
        })
        .collect();
    let damaged = count - accounts.len();
    Some((accounts, damaged))
}

fn decode(blob: &[u8]) -> Option<(Vec<Account>, usize)> {
    let mut plain = dpapi::unprotect(blob)?;
    let accounts = from_plain_json(&plain);
    wipe(&mut plain);
    accounts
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
/// never an empty list. If only some entries are damaged, the others are returned.
pub fn load(path: &Path) -> Result<Vec<Account>, LoadError> {
    let blob = match userdata::read_file(path) {
        Ok(blob) => blob,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(LoadError::Unreadable(e)),
    };
    let decoded = decode(&blob);
    if let Some((accounts, 0)) = decoded {
        return Ok(accounts);
    }
    // Keep the damaged file, so the next save does not destroy it.
    let backup = keep_copy(path, &blob).map_err(LoadError::Unreadable)?;
    match decoded {
        Some((accounts, _)) => Ok(accounts),
        None => Err(LoadError::Damaged { backup }),
    }
}

/// The saved accounts without their passwords.
pub fn list(path: &Path) -> Result<Vec<Entry>, LoadError> {
    load(path).map(|accounts| entries(&accounts))
}

/// Reads one account again, as another window may have changed it.
pub fn find(path: &Path, id: &str) -> Result<Account, String> {
    load(path)
        .map_err(|e| format!("Could not read the saved accounts: {e}"))?
        .into_iter()
        .find(|a| a.id == id)
        .ok_or_else(|| "That account is no longer saved.".into())
}

/// Changes the list that is on disk now, not a copy read earlier, and returns the new list.
/// Another window can keep this waiting, so call it off the UI thread.
pub fn update(
    path: &Path,
    change: impl FnOnce(&mut Vec<Account>) -> Result<(), String>,
) -> Result<Vec<Entry>, String> {
    let failed = |e: io::Error| format!("Could not save the account list: {e}");
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(failed)?;
    }
    let _lock = userdata::lock(path).map_err(failed)?;
    let mut accounts = match load(path) {
        Ok(accounts) => accounts,
        // A copy of the damaged file is kept, so a new list can be started.
        Err(LoadError::Damaged { .. }) => Vec::new(),
        Err(LoadError::Unreadable(e)) => return Err(failed(e)),
    };
    change(&mut accounts)?;
    save(path, &accounts).map_err(failed)?;
    Ok(entries(&accounts))
}

fn save(path: &Path, accounts: &[Account]) -> io::Result<()> {
    let blob = dpapi::protect(to_plain_json(accounts).as_bytes())
        .ok_or_else(|| io::Error::other("could not encrypt the account list"))?;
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
        // SAFETY: Windows made the buffer, of that size, and it is freed once.
        unsafe {
            let buffer = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
            let bytes = buffer.to_vec();
            super::wipe(buffer);
            LocalFree(output.pbData.cast());
            Some(bytes)
        }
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
    use std::thread;

    use super::*;

    #[test]
    fn parses_known_requests_only() {
        assert_eq!(
            parse_request(r#"{"op":"list","email":"a@b.c"}"#),
            Some(Request::List {
                email: "a@b.c".into()
            })
        );
        // A password in the message is not even looked at.
        assert_eq!(
            parse_request(r#"{"op":"add","name":"x","email":"a@b.c","password":"pw"}"#),
            Some(Request::Add)
        );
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
            Some(Request::Switch { id: "a".into() })
        );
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
        assert_eq!(&*list[0].password, "new");
    }

    #[test]
    fn the_page_gets_no_passwords_or_whole_emails() {
        let mut list = Vec::new();
        add(&mut list, "main", "jane@b.c", "hunter2-secret").unwrap();
        add(&mut list, "other", "x@d.e", "pw").unwrap();
        let shown = public_json(&entries(&list), " JANE@b.c ");
        assert_eq!(shown[0]["name"], "main");
        assert_eq!(shown[0]["email"], "j***@b.c");
        assert_eq!(shown[0]["isCurrent"], true);
        assert_eq!(shown[1]["isCurrent"], false);
        assert!(!shown.to_string().contains("hunter2"));
        assert_eq!(public_json(&entries(&list), "")[0]["isCurrent"], false);
    }

    #[test]
    fn passwords_are_not_printed() {
        let mut list = Vec::new();
        add(&mut list, "main", "a@b.c", "hunter2-secret").unwrap();
        assert!(!format!("{list:?}").contains("hunter2"));
    }

    #[test]
    fn plain_json_survives_any_text() {
        let mut list = Vec::new();
        let password = "q\"\\\n\u{1}</script>é🌙";
        add(&mut list, "ma\"in", "a@b.c", password).unwrap();
        add(&mut list, "two", "b@b.c", "pw").unwrap();
        let plain = to_plain_json(&list);
        assert_eq!(from_plain_json(plain.as_bytes()), Some((list.clone(), 0)));
        assert_eq!(from_plain_json(b"[]"), Some((Vec::new(), 0)));

        let script = login_script(&list[0]);
        let json = script
            .strip_prefix("window.__nebulaFill(")
            .and_then(|rest| rest.strip_suffix(");"))
            .unwrap();
        let login: Value = serde_json::from_str(json).unwrap();
        assert_eq!(login, json!({ "email": "a@b.c", "password": password }));
    }

    #[test]
    fn importing_keeps_the_accounts_that_are_there() {
        let (mut list, mut old) = (Vec::new(), Vec::new());
        add(&mut list, "main", "a@b.c", "new").unwrap();
        add(&mut old, "old", "A@b.c", "old").unwrap();
        add(&mut old, "second", "b@b.c", "pw").unwrap();
        let mut broken = old[1].clone();
        broken.email = "nobody".into();
        old.push(broken);
        let merged = merge(&mut list, &old);
        assert_eq!(
            merged,
            Merged {
                added: 1,
                kept: 1,
                refused: 1
            }
        );
        assert_eq!((list.len(), &*list[0].password), (2, "new"));
        assert!(merged.text().contains("1 account was already saved here"));
        assert_eq!(Merged::default().text(), "Imported.");
    }

    #[test]
    fn remove_by_id() {
        let mut list = Vec::new();
        let id = add(&mut list, "main", "a@b.c", "pw").unwrap();
        assert!(!remove(&mut list, "missing"));
        assert!(remove(&mut list, &id));
        assert!(list.is_empty());
    }

    #[cfg(windows)]
    /// In a folder that is not there yet.
    fn scratch_file(test: &str) -> (userdata::Scratch, std::path::PathBuf) {
        let dir = userdata::Scratch::new(&format!("accounts-{test}"));
        let path = dir.join("new").join(FILE_NAME);
        (dir, path)
    }

    #[cfg(windows)]
    #[test]
    fn copies_running_side_by_side_keep_each_others_accounts() {
        let (_dir, path) = scratch_file("two");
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
    }

    #[cfg(windows)]
    #[test]
    fn an_unreadable_list_is_never_replaced_by_an_empty_one() {
        use std::os::windows::fs::OpenOptionsExt;
        let (_dir, path) = scratch_file("busy");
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
    }

    #[cfg(windows)]
    #[test]
    fn damaged_files_are_reported_and_every_copy_is_kept() {
        let (_dir, path) = scratch_file("damaged");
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
        assert_eq!(super::list(&path).unwrap(), list);
        assert_eq!(kept("bak").as_deref(), Some(&b"first"[..]));
        assert_eq!(kept("bak1").as_deref(), Some(&b"second"[..]));
    }

    #[cfg(windows)]
    #[test]
    fn stored_file_round_trips_and_is_not_plain_text() {
        let (_dir, path) = scratch_file("plain");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut list = Vec::new();
        add(&mut list, "main", "a@b.c", "hunter2-secret").unwrap();
        save(&path, &list).unwrap();

        let raw = fs::read(&path).unwrap();
        assert!(!String::from_utf8_lossy(&raw).contains("hunter2-secret"));
        assert_eq!(load(&path).unwrap(), list);
    }

    #[cfg(windows)]
    #[test]
    fn one_damaged_entry_costs_neither_the_others_nor_itself() {
        let (_dir, path) = scratch_file("entry");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let plain =
            br#"[{"id":"1","name":"x","email":"a@b.c","password":"pw"},{"id":"2","name":"y"}]"#;
        let blob = dpapi::protect(plain).unwrap();
        fs::write(&path, &blob).unwrap();
        assert_eq!(load(&path).unwrap().len(), 1);
        assert_eq!(fs::read(path.with_extension("bak")).unwrap(), blob);
        assert_eq!(&*find(&path, "1").unwrap().password, "pw");
        assert!(find(&path, "2").is_err());
    }

    #[cfg(windows)]
    #[test]
    fn an_empty_file_is_damaged_rather_than_an_empty_list() {
        let (_dir, path) = scratch_file("empty");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "").unwrap();
        let error = load(&path).unwrap_err();
        assert!(matches!(&error, LoadError::Damaged { backup } if backup.is_file()));
        assert!(error.to_string().contains("accounts.bak"), "{error}");
    }

    #[cfg(windows)]
    #[test]
    fn a_damaged_file_that_cannot_be_copied_is_left_alone() {
        let (_dir, path) = scratch_file("full");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "damaged").unwrap();
        fs::write(path.with_extension("bak"), "other").unwrap();
        for number in 1..100 {
            fs::write(path.with_extension(format!("bak{number}")), "other").unwrap();
        }
        assert!(matches!(load(&path), Err(LoadError::Unreadable(_))));
        assert!(update(&path, |_| panic!("the list was changed")).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"damaged");
    }

    #[cfg(windows)]
    #[test]
    fn a_refused_change_keeps_the_damaged_file() {
        let (_dir, path) = scratch_file("refused");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "damaged").unwrap();
        assert!(update(&path, |_| Err("no".into())).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"damaged");
    }
}
