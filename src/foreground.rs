//! Tells the app when Nebula stops or starts being the program in front.
//!
//! The pages cannot work this out themselves: each web view only knows its own focus, so
//! clicking the dock looks the same to Discord as switching to another program.

#[cfg(target_os = "windows")]
mod hook {
    use std::{cell::RefCell, mem::size_of, ptr, time::Duration};

    use tao::event_loop::EventLoopProxy;
    use windows_sys::Win32::{
        Foundation::HWND,
        System::{SystemInformation::GetTickCount, Threading::GetCurrentProcessId},
        UI::{
            Accessibility::{SetWinEventHook, HWINEVENTHOOK},
            Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
            WindowsAndMessaging::{
                GetForegroundWindow, GetWindowThreadProcessId, IsWindowVisible,
                EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_SWITCHSTART,
                WINEVENT_OUTOFCONTEXT,
            },
        },
    };

    use crate::app::AppEvent;

    thread_local! {
        /// The hook calls back on the thread that set it, which is the event loop's.
        static PROXY: RefCell<Option<EventLoopProxy<AppEvent>>> = const { RefCell::new(None) };
    }

    /// `browsers` are the processes of Nebula's web views. They own the windows Discord pops out.
    pub fn is_foreground(browsers: &[u32]) -> bool {
        let mut process = 0;
        // SAFETY: a null or stale window only leaves `process` at zero.
        unsafe {
            let window = GetForegroundWindow();
            // A window that was just hidden can stay in front until another one is chosen.
            if IsWindowVisible(window) == 0 {
                return false;
            }
            GetWindowThreadProcessId(window, &mut process);
            process == GetCurrentProcessId() || (process != 0 && browsers.contains(&process))
        }
    }

    /// How long ago the mouse or keyboard was last used, in any program.
    pub fn idle_time() -> Duration {
        let mut info = LASTINPUTINFO {
            cbSize: size_of::<LASTINPUTINFO>() as u32,
            dwTime: 0,
        };
        // SAFETY: `info` says its own size and outlives the call.
        let millis = unsafe {
            if GetLastInputInfo(&mut info) == 0 {
                return Duration::ZERO;
            }
            // Both count from when Windows started, and start over after 49 days.
            GetTickCount().wrapping_sub(info.dwTime)
        };
        Duration::from_millis(millis.into())
    }

    unsafe extern "system" fn on_change(
        _: HWINEVENTHOOK,
        _: u32,
        _: HWND,
        _: i32,
        _: i32,
        _: u32,
        _: u32,
    ) {
        PROXY.with_borrow(|proxy| {
            if let Some(proxy) = proxy {
                let _ = proxy.send_event(AppEvent::ForegroundChanged);
            }
        });
    }

    /// Call once, from the event loop's thread. The hooks live as long as the program.
    /// The events between these two ranges, such as every mouse capture, menu and drag in any
    /// program, would only wake Nebula for nothing.
    pub fn watch(proxy: EventLoopProxy<AppEvent>) {
        PROXY.set(Some(proxy));
        for (first, last) in [
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
            (EVENT_SYSTEM_SWITCHSTART, EVENT_SYSTEM_MINIMIZEEND),
        ] {
            // SAFETY: `on_change` matches WINEVENTPROC and is a plain function.
            let hook = unsafe {
                SetWinEventHook(
                    first,
                    last,
                    ptr::null_mut(),
                    Some(on_change),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT,
                )
            };
            if hook.is_null() {
                eprintln!("could not watch for the foreground window");
            }
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod hook {
    use tao::event_loop::EventLoopProxy;

    use crate::app::AppEvent;

    pub fn is_foreground(_: &[u32]) -> bool {
        true
    }

    pub fn idle_time() -> std::time::Duration {
        std::time::Duration::ZERO
    }

    pub fn watch(_: EventLoopProxy<AppEvent>) {}
}

pub use hook::{idle_time, is_foreground, watch};
