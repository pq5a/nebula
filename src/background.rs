//! The picture behind Discord. The page shrinks and encodes it, so it is kept as the data URL
//! the page made and handed back unchanged.

use std::{
    fs, io,
    path::Path,
    sync::{Mutex, MutexGuard},
};

use crate::{prefs, userdata};

pub const BLUR_KEY: &str = "background-blur";
const FILE_NAME: &str = "background-image.txt";
const PREFIXES: [&str; 2] = ["data:image/webp;base64,", "data:image/jpeg;base64,"];
const MAX_BYTES: usize = 16 * 1024 * 1024;
/// CSS pixels.
const MAX_BLUR: u32 = 40;

/// A picture is read on another thread, which must not meet one being replaced.
static FILE: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    FILE.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn is_image(data_url: &str) -> bool {
    is_image_within(data_url, MAX_BYTES)
}

/// Whether this is a picture as the page encodes them, and safe to write into a page.
pub fn is_image_within(data_url: &str, max_bytes: usize) -> bool {
    data_url.len() <= max_bytes
        && PREFIXES
            .iter()
            .find_map(|prefix| data_url.strip_prefix(prefix))
            .is_some_and(|data| {
                !data.is_empty()
                    && data
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
            })
}

pub fn exists(data_dir: &Path) -> bool {
    data_dir.join(FILE_NAME).is_file()
}

/// Whether the picture should be shown. Full performance hides it but keeps the file.
pub fn is_wanted(data_dir: &Path) -> bool {
    exists(data_dir) && !prefs::performance(data_dir)
}

pub fn load(data_dir: &Path) -> Option<String> {
    let text = {
        let _guard = lock();
        fs::read_to_string(data_dir.join(FILE_NAME)).ok()?
    };
    is_image(&text).then_some(text)
}

pub fn save(data_dir: &Path, data_url: &str) -> Result<(), String> {
    if !is_image(data_url) {
        return Err("That picture could not be used.".into());
    }
    let _guard = lock();
    let file = data_dir.join(FILE_NAME);
    let staged = data_dir.join(format!("{FILE_NAME}.tmp"));
    // The other windows use the same files.
    userdata::lock(&file)
        .and_then(|_file_lock| {
            let result = userdata::replace_file(&file, &staged, data_url.as_bytes());
            if result.is_err() {
                let _ = fs::remove_file(&staged);
            }
            result
        })
        .map_err(|e| format!("The picture could not be saved: {e}"))
}

pub fn remove(data_dir: &Path) -> io::Result<()> {
    let _guard = lock();
    let file = data_dir.join(FILE_NAME);
    if !file.exists() {
        return Ok(());
    }
    let _file_lock = userdata::lock(&file)?;
    match fs::remove_file(file) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

pub fn parse_blur(text: &str) -> Option<u32> {
    text.trim().parse().ok().filter(|blur| *blur <= MAX_BLUR)
}

pub fn blur(data_dir: &Path) -> u32 {
    userdata::get(data_dir, BLUR_KEY)
        .and_then(|text| parse_blur(&text))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_encoded_pictures_are_accepted() {
        assert!(is_image("data:image/webp;base64,UklGRg=="));
        assert!(is_image("data:image/jpeg;base64,/9j/4AAQ"));
        assert!(!is_image("data:image/webp;base64,"));
        assert!(!is_image("data:image/svg+xml;base64,PHN2Zz4="));
        assert!(!is_image("data:text/html;base64,PGI+"));
        assert!(!is_image("data:image/webp;base64,x\");alert(1)//"));
    }

    #[test]
    fn setup_encodes_pictures_as_the_settings_do() {
        let function = |page: &str, name: &str| {
            let page = page.replace('\r', "");
            let rest = page.split_once(&format!("  function {name}(")).unwrap().1;
            let body = rest.split_once("\n  }\n").unwrap().0;
            // The settings also add where a cursor points here, and setup does that later.
            body.split("    return encodeCanvas(small")
                .next()
                .and_then(|body| body.split("    var centre =").next())
                .unwrap()
                .to_owned()
        };
        for name in ["encodeCanvas", "encodeCursor"] {
            assert_eq!(
                function(include_str!("setup.html"), name),
                function(include_str!("chrome.js"), name),
                "{name}"
            );
        }
    }

    #[test]
    fn a_picture_can_be_saved_and_removed() {
        let dir = userdata::Scratch::new("background");
        let picture = "data:image/webp;base64,UklGRg==";
        assert_eq!(load(&dir), None);
        remove(&dir).unwrap();
        save(&dir, picture).unwrap();
        assert!(save(&dir, "nonsense").is_err());
        assert_eq!(load(&dir).as_deref(), Some(picture));
        prefs::set_switch(&dir, prefs::PERFORMANCE_KEY, true).unwrap();
        assert!(exists(&dir) && !is_wanted(&dir));
        prefs::set_switch(&dir, prefs::PERFORMANCE_KEY, false).unwrap();
        assert!(is_wanted(&dir));
        remove(&dir).unwrap();
        assert!(!exists(&dir));

        // A folder is in the way, so the write fails and leaves nothing behind.
        fs::create_dir(dir.join(FILE_NAME)).unwrap();
        assert!(save(&dir, picture).is_err());
        assert!(!dir.join(format!("{FILE_NAME}.tmp")).exists());
    }

    #[test]
    fn blur_stays_in_range() {
        assert_eq!(parse_blur("0"), Some(0));
        assert_eq!(parse_blur("40\n"), Some(40));
        assert_eq!(parse_blur("41"), None);
        assert_eq!(parse_blur("-1"), None);
        assert_eq!(parse_blur("1;x"), None);
    }
}
