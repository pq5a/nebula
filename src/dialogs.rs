//! Windows' own "Save as" and "Open" dialogs, which block, so call them off the UI thread. Also
//! the box that shows an error.

use std::path::PathBuf;

/// The kind of file a dialog is for.
#[derive(Clone, Copy)]
pub struct FileKind {
    pub name: &'static str,
    pub extension: &'static str,
}

pub const EXPORT: FileKind = FileKind {
    name: "Nebula export",
    extension: "json",
};

#[cfg(target_os = "windows")]
fn choose(
    owner: isize,
    kind: FileKind,
    suggested: Option<&str>,
) -> Result<Option<PathBuf>, String> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt};
    use windows_sys::Win32::{
        System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED},
        UI::Controls::Dialogs::{
            CommDlgExtendedError, GetOpenFileNameW, GetSaveFileNameW, OFN_FILEMUSTEXIST,
            OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST,
            OPENFILENAMEW,
        },
    };

    let wide = |text: &str| text.encode_utf16().collect::<Vec<u16>>();
    let filter = wide(&format!(
        "{0} (*.{1})\0*.{1}\0All files\0*.*\0\0",
        kind.name, kind.extension
    ));
    let extension = wide(&format!("{}\0", kind.extension));
    let mut path = vec![0u16; 32 * 1024];
    let name = wide(suggested.unwrap_or(""));
    path[..name.len()].copy_from_slice(&name);

    // SAFETY: every pointer refers to a buffer that outlives the call, and the path buffer's
    // real length is passed along.
    let (was_chosen, error) = unsafe {
        let com = CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
        let mut request: OPENFILENAMEW = std::mem::zeroed();
        request.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        request.hwndOwner = owner as _;
        request.lpstrFilter = filter.as_ptr();
        request.lpstrDefExt = extension.as_ptr();
        request.lpstrFile = path.as_mut_ptr();
        request.nMaxFile = path.len() as u32;
        request.Flags = OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST | OFN_HIDEREADONLY;
        let result = if suggested.is_some() {
            request.Flags |= OFN_OVERWRITEPROMPT;
            GetSaveFileNameW(&mut request)
        } else {
            request.Flags |= OFN_FILEMUSTEXIST;
            GetOpenFileNameW(&mut request)
        };
        // Zero when the user closed the dialog.
        let error = if result == 0 {
            CommDlgExtendedError()
        } else {
            0
        };
        if com >= 0 {
            CoUninitialize();
        }
        (result != 0, error)
    };
    if error != 0 {
        return Err(format!(
            "Windows could not open the file window (error {error:#x})."
        ));
    }
    let length = path.iter().position(|unit| *unit == 0).unwrap_or(0);
    Ok((was_chosen && length > 0).then(|| OsString::from_wide(&path[..length]).into()))
}

#[cfg(not(target_os = "windows"))]
fn choose(_: isize, _: FileKind, _: Option<&str>) -> Result<Option<PathBuf>, String> {
    Ok(None)
}

/// Nothing means the user closed the dialog.
pub fn save_file(owner: isize, kind: FileKind, suggested: &str) -> Result<Option<PathBuf>, String> {
    choose(owner, kind, Some(suggested))
}

/// Nothing means the user closed the dialog.
pub fn open_file(owner: isize, kind: FileKind) -> Result<Option<PathBuf>, String> {
    choose(owner, kind, None)
}

#[cfg(target_os = "windows")]
pub fn show_error(text: &str) {
    use std::ptr::null_mut;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        MessageBoxW, MB_ICONERROR, MB_OK, MB_TOPMOST,
    };

    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (text, title) = (wide(text), wide("Nebula"));
    // SAFETY: both texts end in a zero and outlive the call.
    unsafe {
        MessageBoxW(
            null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR | MB_TOPMOST,
        )
    };
}

#[cfg(not(target_os = "windows"))]
pub fn show_error(text: &str) {
    eprintln!("{text}");
}
