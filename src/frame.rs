//! Fits the maximized window to the screen.
//!
//! tao keeps a pixel free for a taskbar that hides itself, but on three sides instead of one,
//! and nothing paints it. It showed as a white line until the window was restored once.

use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
    Graphics::Gdi::{
        ClientToScreen, ExcludeClipRect, GetMonitorInfoW, GetWindowDC, MonitorFromRect, PatBlt,
        ReleaseDC, BLACKNESS, MONITORINFO, MONITOR_DEFAULTTONULL,
    },
    UI::{
        Shell::{
            DefSubclassProc, SHAppBarMessage, SetWindowSubclass, ABE_BOTTOM, ABE_LEFT, ABE_RIGHT,
            ABE_TOP, ABM_GETAUTOHIDEBAREX, APPBARDATA,
        },
        WindowsAndMessaging::{
            GetClientRect, GetWindowRect, IsZoomed, NCCALCSIZE_PARAMS, WM_NCACTIVATE,
            WM_NCCALCSIZE, WM_NCPAINT,
        },
    },
};

const SUBCLASS_ID: usize = 1;

/// Call from the window's own thread, before the window is shown.
pub fn watch(window: HWND) {
    // SAFETY: the window is alive, and `on_message` needs nothing that could be freed.
    unsafe { SetWindowSubclass(window, Some(on_message), SUBCLASS_ID, 0) };
}

unsafe extern "system" fn on_message(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if message == WM_NCCALCSIZE && wparam != 0 && IsZoomed(window) != 0 {
        // SAFETY: Windows passes this structure whenever `wparam` is not zero.
        let area = &mut (*(lparam as *mut NCCALCSIZE_PARAMS)).rgrc[0];
        if let Some(screen) = screen(area) {
            let hides_taskbar = |edge| hides_taskbar(edge, screen.rcMonitor);
            *area = inside_taskbar(screen.rcWork, hides_taskbar);
            return 0;
        }
    }
    let result = DefSubclassProc(window, message, wparam, lparam);
    if matches!(message, WM_NCPAINT | WM_NCACTIVATE) && IsZoomed(window) != 0 {
        paint_edges(window);
    }
    result
}

/// The screen most of `area` is on. Its `rcWork` is the part no taskbar takes.
pub fn screen(area: &RECT) -> Option<MONITORINFO> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `info` says its own size and outlives the call.
    unsafe {
        let monitor = MonitorFromRect(area, MONITOR_DEFAULTTONULL);
        (!monitor.is_null() && GetMonitorInfoW(monitor, &mut info) != 0).then_some(info)
    }
}

/// Whether a taskbar hides at this edge of the screen that covers `screen`.
fn hides_taskbar(edge: u32, screen: RECT) -> bool {
    let mut data = APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        uEdge: edge,
        rc: screen,
        ..Default::default()
    };
    // SAFETY: `data` says its own size and outlives the call.
    unsafe { SHAppBarMessage(ABM_GETAUTOHIDEBAREX, &mut data) != 0 }
}

/// Leaves a pixel on the edges where a taskbar hides, or the mouse could not bring it back.
fn inside_taskbar(mut area: RECT, hides_taskbar: impl Fn(u32) -> bool) -> RECT {
    let pixel = |edge| i32::from(hides_taskbar(edge));
    area.left += pixel(ABE_LEFT);
    area.top += pixel(ABE_TOP);
    area.right -= pixel(ABE_RIGHT);
    area.bottom -= pixel(ABE_BOTTOM);
    area
}

/// Blackens what the window covers outside its content, which Windows leaves white.
fn paint_edges(window: HWND) {
    let (mut frame, mut content) = (RECT::default(), RECT::default());
    let mut origin = Default::default();
    // SAFETY: the window is alive, the values outlive the calls, and the context is released.
    unsafe {
        if GetWindowRect(window, &mut frame) == 0
            || GetClientRect(window, &mut content) == 0
            || ClientToScreen(window, &mut origin) == 0
        {
            return;
        }
        let context = GetWindowDC(window);
        if context.is_null() {
            return;
        }
        let (left, top) = (origin.x - frame.left, origin.y - frame.top);
        ExcludeClipRect(
            context,
            left,
            top,
            left + content.right,
            top + content.bottom,
        );
        let (width, height) = (frame.right - frame.left, frame.bottom - frame.top);
        PatBlt(context, 0, 0, width, height, BLACKNESS);
        ReleaseDC(window, context);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fitted(taskbar: Option<u32>) -> [i32; 4] {
        let screen = RECT {
            left: 0,
            top: -1080,
            right: 1920,
            bottom: 0,
        };
        let area = inside_taskbar(screen, |edge| Some(edge) == taskbar);
        [area.left, area.top, area.right, area.bottom]
    }

    #[test]
    fn only_the_taskbars_edge_is_kept_free() {
        assert_eq!(fitted(None), [0, -1080, 1920, 0]);
        assert_eq!(fitted(Some(ABE_LEFT)), [1, -1080, 1920, 0]);
        assert_eq!(fitted(Some(ABE_TOP)), [0, -1079, 1920, 0]);
        assert_eq!(fitted(Some(ABE_RIGHT)), [0, -1080, 1919, 0]);
        assert_eq!(fitted(Some(ABE_BOTTOM)), [0, -1080, 1920, -1]);
    }
}
