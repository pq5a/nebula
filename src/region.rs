//! How this PC writes times and dates. The pages only know Windows' display language, which can
//! differ from the regional format.

use serde_json::{json, Value};

/// The regional format's locale, and the hour cycle and digits of its short time.
pub fn json() -> Value {
    let (locale, time) = read();
    from(&locale, &time)
}

fn from(locale: &str, time: &str) -> Value {
    json!({
        "locale": locale,
        "hourCycle": if time.contains('H') { "h23" } else { "h12" },
        "hour": if time.to_lowercase().contains("hh") { "2-digit" } else { "numeric" },
    })
}

#[cfg(target_os = "windows")]
fn read() -> (String, String) {
    use std::ptr::null;
    use windows_sys::Win32::Globalization::{
        GetLocaleInfoEx, GetUserDefaultLocaleName, LOCALE_SSHORTTIME,
    };

    fn text(units: &[u16], length: i32) -> String {
        // The length counts the closing zero, and is zero on failure.
        let length = usize::try_from(length - 1).unwrap_or(0);
        String::from_utf16_lossy(&units[..length])
    }

    let mut locale = [0u16; 85];
    let mut time = [0u16; 80];
    // SAFETY: both calls get a buffer and its length. Null stands for the user's own locale.
    unsafe {
        let locale_length = GetUserDefaultLocaleName(locale.as_mut_ptr(), locale.len() as i32);
        let time_length = GetLocaleInfoEx(
            null(),
            LOCALE_SSHORTTIME,
            time.as_mut_ptr(),
            time.len() as i32,
        );
        (text(&locale, locale_length), text(&time, time_length))
    }
}

#[cfg(not(target_os = "windows"))]
fn read() -> (String, String) {
    (String::new(), String::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_short_time_sets_the_clock() {
        for (time, cycle, hour) in [
            ("h:mm tt", "h12", "numeric"),
            ("hh:mm tt", "h12", "2-digit"),
            ("H:mm", "h23", "numeric"),
            ("HH:mm", "h23", "2-digit"),
        ] {
            let region = from("en-GB", time);
            assert_eq!(region["hourCycle"], cycle, "{time}");
            assert_eq!(region["hour"], hour, "{time}");
        }
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn this_pc_has_a_region() {
        let (locale, time) = read();
        assert!(!locale.is_empty() && !locale.contains('\0'), "{locale:?}");
        assert!(time.to_lowercase().contains('h'), "{time:?}");
    }
}
