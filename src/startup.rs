//! Starting Nebula when the user signs in, through the registry's `Run` key. The registry is
//! the only place this is saved.

use std::{
    ffi::{OsStr, OsString},
    iter::once,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    ptr::null_mut,
};

use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS},
    System::Com::CoTaskMemFree,
    System::Registry::{
        RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ,
    },
    UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath},
};

use crate::{flavor, setup};

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

/// The dev build has its own entry, so turning one on or off leaves the other alone.
const VALUE: &str = if flavor::CHECKS_FOR_UPDATES {
    "Nebula"
} else {
    "Nebula Dev"
};

fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain(once(0)).collect()
}

/// The longest path Windows allows, in UTF-16 units.
const MAX_PATH_UNITS: usize = 32_768;

/// Quoted, or Windows would cut a path with spaces at the first one.
fn command_for(exe: &Path) -> OsString {
    let mut command = OsString::from("\"");
    command.push(exe);
    command.push("\"");
    command
}

fn exists(key: &str, value: &str) -> bool {
    let (key, value) = (wide(key), wide(value));
    // SAFETY: both names are NUL-terminated, and no data is asked for.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            null_mut(),
            null_mut(),
        )
    };
    status == ERROR_SUCCESS
}

fn read(key: &str, value: &str) -> Option<OsString> {
    let (key, value) = (wide(key), wide(value));
    let mut data = vec![0u16; MAX_PATH_UNITS];
    let mut bytes = (data.len() * 2) as u32;
    // SAFETY: both names are NUL-terminated, and `bytes` is the size of `data`.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            data.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    let length = (bytes as usize / 2).saturating_sub(1);
    (status == ERROR_SUCCESS).then(|| OsString::from_wide(&data[..length]))
}

/// The program an entry starts, as `command_for` wrote it.
fn target_of(command: &OsStr) -> PathBuf {
    PathBuf::from(command.to_string_lossy().trim_matches('"'))
}

fn downloads_dir() -> Option<PathBuf> {
    let mut text = null_mut();
    // SAFETY: on success `text` is a NUL-terminated string, which is read before it is freed.
    // Freeing a null pointer does nothing.
    unsafe {
        let result = SHGetKnownFolderPath(&FOLDERID_Downloads, 0, null_mut(), &mut text);
        let dir = (result >= 0 && !text.is_null()).then(|| {
            let length = (0..).take_while(|at| *text.add(*at) != 0).count();
            PathBuf::from(OsString::from_wide(std::slice::from_raw_parts(
                text, length,
            )))
        });
        CoTaskMemFree(text.cast());
        dir
    }
}

fn is_inside(exe: &Path, dir: &Path) -> bool {
    exe.ancestors()
        .skip(1)
        .any(|parent| setup::same_path(parent, dir))
}

/// Whether this copy is in a folder that programs are only passing through.
fn is_passing_through(exe: &Path) -> bool {
    is_inside(exe, &std::env::temp_dir()) || downloads_dir().is_some_and(|dir| is_inside(exe, &dir))
}

fn write(key: &str, value: &str, text: &OsStr) -> Result<(), String> {
    let (key, value, data) = (wide(key), wide(value), wide(text));
    let bytes = u32::try_from(data.len() * 2).map_err(|_| "the path is too long")?;
    // SAFETY: the names are NUL-terminated, and `bytes` is the length of `data`.
    let status = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            value.as_ptr(),
            REG_SZ,
            data.as_ptr().cast(),
            bytes,
        )
    };
    match status {
        ERROR_SUCCESS => Ok(()),
        code => Err(format!("Windows refused the startup entry (error {code})")),
    }
}

fn delete(key: &str, value: &str) -> Result<(), String> {
    let (key, value) = (wide(key), wide(value));
    // SAFETY: both names are NUL-terminated.
    let status = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr()) };
    match status {
        ERROR_SUCCESS | ERROR_FILE_NOT_FOUND => Ok(()),
        code => Err(format!(
            "Windows would not remove the startup entry (error {code})"
        )),
    }
}

fn set_in(key: &str, value: &str, exe: Option<&Path>) -> Result<(), String> {
    match exe {
        Some(exe) => write(key, value, &command_for(exe)),
        None => delete(key, value),
    }
}

/// Points an existing entry at `exe`. Never adds one. A copy that is passing through only takes
/// over an entry that no longer works.
fn refresh_in(key: &str, value: &str, exe: &Path, is_passing: bool) -> Result<(), String> {
    let Some(command) = read(key, value) else {
        return Ok(());
    };
    if is_passing && target_of(&command).is_file() {
        return Ok(());
    }
    set_in(key, value, Some(exe))
}

fn current_exe() -> Result<PathBuf, String> {
    std::env::current_exe().map_err(|e| format!("could not find nebula.exe: {e}"))
}

pub fn is_enabled() -> bool {
    exists(RUN_KEY, VALUE)
}

pub fn set_enabled(enabled: bool) -> Result<(), String> {
    let exe = enabled.then(current_exe).transpose()?;
    set_for(exe.as_deref())
}

/// Starts `exe` with Windows, or nothing. Setup uses it, as it runs from another copy.
pub fn set_for(exe: Option<&Path>) -> Result<(), String> {
    set_in(RUN_KEY, VALUE, exe)
}

/// Call at launch, so an entry still works after Nebula has been moved or reinstalled.
pub fn refresh_path() {
    let result =
        current_exe().and_then(|exe| refresh_in(RUN_KEY, VALUE, &exe, is_passing_through(&exe)));
    if let Err(e) = result {
        eprintln!("{e}");
    }
}

#[cfg(test)]
mod tests {
    use windows_sys::Win32::System::Registry::RegDeleteTreeW;

    use super::*;

    /// A key of this test's own, removed afterwards. Never the real `Run` key.
    struct TestKey(String);

    impl Drop for TestKey {
        fn drop(&mut self) {
            let key = wide(&self.0);
            // SAFETY: the name is NUL-terminated.
            unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, key.as_ptr()) };
        }
    }

    #[test]
    fn the_entry_is_added_refreshed_and_removed() {
        let key = TestKey(format!(r"Software\Nebula-Test-{}", std::process::id()));
        let key = key.0.as_str();
        let first = Path::new(r"C:\Program Files\Nébula\Nebula.exe");
        let second = Path::new(r"D:\Nebula.exe");

        assert!(!exists(key, VALUE));
        refresh_in(key, VALUE, first, false).unwrap();
        assert!(!exists(key, VALUE));
        set_in(key, VALUE, None).unwrap();

        set_in(key, VALUE, Some(first)).unwrap();
        assert!(exists(key, VALUE));
        assert_eq!(
            read(key, VALUE).unwrap(),
            r#""C:\Program Files\Nébula\Nebula.exe""#
        );
        refresh_in(key, VALUE, second, false).unwrap();
        assert_eq!(read(key, VALUE).unwrap(), r#""D:\Nebula.exe""#);

        set_in(key, VALUE, None).unwrap();
        assert!(!exists(key, VALUE));
    }

    #[test]
    fn a_download_only_takes_over_a_broken_entry() {
        let key = TestKey(format!(r"Software\Nebula-Test-{}-b", std::process::id()));
        let key = key.0.as_str();
        let installed = std::env::current_exe().unwrap();
        let download = Path::new(r"C:\Downloads\Nebula.exe");

        set_in(key, VALUE, Some(&installed)).unwrap();
        refresh_in(key, VALUE, download, true).unwrap();
        assert_eq!(target_of(&read(key, VALUE).unwrap()), installed);

        set_in(key, VALUE, Some(Path::new(r"Q:\gone\Nebula.exe"))).unwrap();
        refresh_in(key, VALUE, download, true).unwrap();
        assert_eq!(target_of(&read(key, VALUE).unwrap()), download);
    }

    #[test]
    fn temp_and_downloads_are_passed_through() {
        assert!(is_passing_through(
            &std::env::temp_dir().join("a").join("Nebula.exe")
        ));
        let downloads = downloads_dir().unwrap();
        assert!(is_passing_through(&downloads.join("Nebula.exe")));
        assert!(!is_passing_through(Path::new(
            r"C:\Program Files\Nebula\Nebula.exe"
        )));
    }

    #[test]
    fn the_command_is_quoted_and_read_back_whole() {
        for path in [
            r"C:\Program Files\Nebula\Nebula.exe",
            r"C:\Users\A & B\N (1)\Nebula.exe",
            r"\\server\my share\Nebula.exe",
        ] {
            let command = command_for(Path::new(path));
            assert_eq!(command, OsString::from(format!("\"{path}\"")));
            assert_eq!(target_of(&command), Path::new(path));
        }
    }

    #[test]
    fn only_folders_inside_temp_count_as_temp() {
        let temp = std::env::temp_dir();
        let shouted = PathBuf::from(temp.to_string_lossy().to_uppercase());
        assert!(is_passing_through(&temp.join("Nebula.exe")));
        assert!(is_passing_through(&shouted.join("gone").join("Nebula.exe")));
        let beside = temp.parent().unwrap().join("Temp-nebula-test");
        assert!(!is_passing_through(&beside.join("Nebula.exe")));
    }
}
