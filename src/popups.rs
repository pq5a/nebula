//! The windows Discord pops out, such as a call, a video or Vencord's QuickCSS. The browser makes
//! and owns them, so they are found by its processes. Hiding one leaves its page running.

use windows_sys::{
    core::{w, BOOL, PCWSTR},
    Win32::{
        Foundation::{HWND, LPARAM},
        UI::WindowsAndMessaging::{
            EnumWindows, GetClassNameW, GetPropW, GetWindowLongPtrW, GetWindowThreadProcessId,
            IsWindowVisible, RemovePropW, SetPropW, ShowWindowAsync, GWL_EXSTYLE, SW_HIDE,
            SW_SHOWNA, WS_EX_NOACTIVATE, WS_EX_TRANSPARENT,
        },
    },
};

/// The browser's own windows. A file dialog is not one of them: it switches Nebula's window off
/// until it is closed, so hiding it would leave no way to enter the PIN.
const CLASS: &str = "Chrome_WidgetWin_";
/// On every window that was hidden by the lock, so that any Nebula window can bring it back.
const MARK: PCWSTR = w!("Nebula-locked");

/// Every window on the desktop, hidden ones too.
pub fn all_windows() -> Vec<HWND> {
    unsafe extern "system" fn add(window: HWND, list: LPARAM) -> BOOL {
        // SAFETY: `list` is the vector below, which nothing else uses meanwhile.
        unsafe { (*(list as *mut Vec<HWND>)).push(window) };
        1
    }

    let mut list: Vec<HWND> = Vec::new();
    // SAFETY: `add` only runs during the call.
    unsafe { EnumWindows(Some(add), &raw mut list as LPARAM) };
    list
}

fn of_browsers(browsers: &[u32]) -> impl Iterator<Item = HWND> + '_ {
    all_windows().into_iter().filter(|window| {
        let mut process = 0;
        let mut class = [0u16; 64];
        // SAFETY: a window that is gone leaves both values at zero.
        let length = unsafe {
            GetWindowThreadProcessId(*window, &mut process);
            GetClassNameW(*window, class.as_mut_ptr(), class.len() as i32)
        };
        process != 0
            && browsers.contains(&process)
            && String::from_utf16_lossy(&class[..length.max(0) as usize]).starts_with(CLASS)
    })
}

/// Hides every window `browsers` have open. Calls in them keep running.
pub fn hide(browsers: &[u32]) {
    for window in of_browsers(browsers) {
        // SAFETY: a window that is gone makes these fail, which is fine.
        unsafe {
            if IsWindowVisible(window) == 0 {
                continue;
            }
            // Tooltips and the like come and go by themselves.
            let style = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32;
            if style & (WS_EX_NOACTIVATE | WS_EX_TRANSPARENT) == 0 {
                // Any value but null.
                SetPropW(window, MARK, window);
            }
            // Not waited for, as the browser may be busy.
            ShowWindowAsync(window, SW_HIDE);
        }
    }
}

/// Brings back what `hide` hid.
pub fn show(browsers: &[u32]) {
    for window in of_browsers(browsers) {
        // SAFETY: as above.
        unsafe {
            if !GetPropW(window, MARK).is_null() {
                RemovePropW(window, MARK);
                ShowWindowAsync(window, SW_SHOWNA);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::ptr::null_mut;

    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, PeekMessageW,
        RegisterClassW, MSG, PM_REMOVE, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP, WS_VISIBLE,
    };

    use super::*;

    fn open(class: PCWSTR) -> HWND {
        // SAFETY: the names are constants, and the window procedure is Windows' own.
        unsafe {
            let info = WNDCLASSW {
                lpfnWndProc: Some(DefWindowProcW),
                lpszClassName: class,
                ..Default::default()
            };
            RegisterClassW(&info);
            let style = WS_POPUP | WS_VISIBLE;
            let (none, extra) = (null_mut(), WS_EX_TOOLWINDOW);
            CreateWindowExW(
                extra,
                class,
                null_mut(),
                style,
                -9000,
                -9000,
                1,
                1,
                none,
                none,
                none,
                null_mut(),
            )
        }
    }

    fn is_visible(window: HWND) -> bool {
        let mut message = MSG::default();
        // SAFETY: the window belongs to this thread.
        unsafe {
            while PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&message);
            }
            IsWindowVisible(window) != 0
        }
    }

    #[test]
    fn only_what_the_lock_hid_comes_back() {
        let me = [std::process::id()];
        let popup = open(w!("Chrome_WidgetWin_1"));
        let closed = open(w!("Chrome_WidgetWin_1"));
        let dialog = open(w!("NebulaTestDialog"));
        // SAFETY: the windows belong to this thread.
        unsafe { ShowWindowAsync(closed, SW_HIDE) };
        assert!(is_visible(popup) && !is_visible(closed) && is_visible(dialog));
        // Another browser's windows are left alone.
        hide(&[]);
        assert!(is_visible(popup));
        // Locking twice, as when a window opens late, changes nothing.
        hide(&me);
        hide(&me);
        assert!(!is_visible(popup) && is_visible(dialog));
        show(&me);
        assert!(is_visible(popup) && !is_visible(closed));
        for window in [popup, closed, dialog] {
            // SAFETY: as above.
            unsafe { DestroyWindow(window) };
        }
    }
}
