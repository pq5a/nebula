//! The fonts installed on this PC, for the user to pick one.

use std::collections::BTreeMap;

use crate::prefs;

/// Windows cuts family names off at this many UTF-16 units.
#[cfg(target_os = "windows")]
const MAX_FAMILY_UNITS: usize = 31;

/// Every installed font family that has letters, in alphabetical order.
pub fn installed() -> Vec<String> {
    tidy(families())
}

/// Sorts the names without regard to case, and leaves out repeats and ones a page cannot use.
fn tidy(names: Vec<String>) -> Vec<String> {
    let by_name: BTreeMap<String, String> = names
        .into_iter()
        .filter(|name| prefs::is_font_name(name))
        .map(|name| (name.to_lowercase(), name))
        .collect();
    by_name.into_values().collect()
}

#[cfg(target_os = "windows")]
fn families() -> Vec<String> {
    use windows_sys::Win32::{
        Foundation::LPARAM,
        Graphics::Gdi::{
            EnumFontFamiliesExW, GetDC, ReleaseDC, DEFAULT_CHARSET, ENUMLOGFONTEXW, LOGFONTW,
            SYMBOL_CHARSET, TEXTMETRICW,
        },
    };

    fn text(units: &[u16]) -> String {
        let length = units.iter().position(|unit| *unit == 0);
        String::from_utf16_lossy(&units[..length.unwrap_or(units.len())])
    }

    unsafe extern "system" fn add(
        font: *const LOGFONTW,
        _: *const TEXTMETRICW,
        _: u32,
        names: LPARAM,
    ) -> i32 {
        // SAFETY: EnumFontFamiliesExW passes an ENUMLOGFONTEXW, and `names` is the list below,
        // which nothing else uses while it runs.
        let (font, names) = unsafe {
            (
                &*font.cast::<ENUMLOGFONTEXW>(),
                &mut *(names as *mut Vec<String>),
            )
        };
        // Symbol fonts would turn every letter into a picture.
        if font.elfLogFont.lfCharSet != SYMBOL_CHARSET as u8 {
            let family = text(&font.elfLogFont.lfFaceName);
            let full = text(&font.elfFullName);
            let is_cut = family.encode_utf16().count() >= MAX_FAMILY_UNITS;
            names.push(if is_cut && full.starts_with(&family) {
                full
            } else {
                family
            });
        }
        1
    }

    let mut names: Vec<String> = Vec::new();
    // SAFETY: the screen's device context is released again, and the callback only runs
    // during the call, while `names` is alive.
    unsafe {
        let screen = GetDC(std::ptr::null_mut());
        if screen.is_null() {
            return names;
        }
        let filter = LOGFONTW {
            lfCharSet: DEFAULT_CHARSET as u8,
            ..std::mem::zeroed()
        };
        EnumFontFamiliesExW(screen, &filter, Some(add), &raw mut names as LPARAM, 0);
        ReleaseDC(std::ptr::null_mut(), screen);
    }
    names
}

#[cfg(not(target_os = "windows"))]
fn families() -> Vec<String> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_sorted_once_each_and_safe() {
        let names = [
            "verdana",
            "Arial",
            "@Batang",
            "Verdana",
            "Bad\"Name",
            "",
            "Bell MT",
        ];
        assert_eq!(
            tidy(names.map(str::to_owned).to_vec()),
            ["Arial", "Bell MT", "Verdana"]
        );
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn the_fonts_of_this_pc_are_found() {
        let fonts = installed();
        assert!(fonts.iter().any(|name| name == "Arial"), "{fonts:?}");
        assert!(!fonts.iter().any(|name| name == "Wingdings"));
    }
}
