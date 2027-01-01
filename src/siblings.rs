//! Lets the open Nebula windows tell each other what changed. Each window is a program of its
//! own, and all of them share one folder of settings and one browser profile.

/// What another window did.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum News {
    /// A setting was saved.
    Settings,
    Background,
    WeatherPlace,
    /// The dock's notes or timer were saved.
    Cards,
    /// Every other window has to close, such as before the shared login is cleared.
    Quit,
    /// The user locked Nebula.
    Lock,
    /// The right PIN was entered.
    Unlock,
}

const ALL: [News; 7] = [
    News::Settings,
    News::Background,
    News::WeatherPlace,
    News::Cards,
    News::Quit,
    News::Lock,
    News::Unlock,
];

impl News {
    fn from_number(number: isize) -> Option<Self> {
        ALL.into_iter().find(|news| *news as isize == number)
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use std::{cell::RefCell, ptr::null_mut, sync::OnceLock};

    use tao::event_loop::EventLoopProxy;
    use windows_sys::Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        System::Threading::GetCurrentProcessId,
        UI::{
            Shell::{DefSubclassProc, SetWindowSubclass},
            WindowsAndMessaging::{
                ChangeWindowMessageFilterEx, PostMessageW, RegisterWindowMessageW, HWND_BROADCAST,
                MSGFLT_ALLOW,
            },
        },
    };

    use super::News;
    use crate::{app::AppEvent, instance};

    const SUBCLASS_ID: usize = 0x4e43;

    thread_local! {
        /// The window procedure runs on the thread that set this, which is the event loop's.
        static PROXY: RefCell<Option<EventLoopProxy<AppEvent>>> = const { RefCell::new(None) };
    }

    /// The message news travels in. The dev build has its own.
    fn message() -> u32 {
        static MESSAGE: OnceLock<u32> = OnceLock::new();
        *MESSAGE.get_or_init(|| {
            let name: Vec<u16> = format!("{}-news\0", instance::name())
                .encode_utf16()
                .collect();
            // SAFETY: the name ends in a zero and outlives the call.
            unsafe { RegisterWindowMessageW(name.as_ptr()) }
        })
    }

    /// Call once, from the event loop's thread.
    pub fn watch(window: isize, proxy: EventLoopProxy<AppEvent>) {
        PROXY.set(Some(proxy));
        // SAFETY: `window` is alive and belongs to this thread, and `on_message` is a plain
        // function that matches SUBCLASSPROC.
        unsafe {
            // Otherwise a window that runs as administrator would hear nothing from the others.
            ChangeWindowMessageFilterEx(window as HWND, message(), MSGFLT_ALLOW, null_mut());
            SetWindowSubclass(window as HWND, Some(on_message), SUBCLASS_ID, 0);
        }
    }

    pub fn tell(news: News) {
        // Zero would be another program's message.
        if message() == 0 {
            return;
        }
        // SAFETY: posting plain numbers. Hidden windows get them too.
        unsafe {
            let me = GetCurrentProcessId() as WPARAM;
            PostMessageW(HWND_BROADCAST, message(), me, news as LPARAM);
        }
    }

    unsafe extern "system" fn on_message(
        window: HWND,
        number: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _: usize,
        _: usize,
    ) -> LRESULT {
        if number == 0 || number != message() {
            return DefSubclassProc(window, number, wparam, lparam);
        }
        let news = News::from_number(lparam);
        if let Some(news) = news.filter(|_| wparam != GetCurrentProcessId() as WPARAM) {
            PROXY.with_borrow(|proxy| {
                if let Some(proxy) = proxy {
                    let _ = proxy.send_event(AppEvent::News(news));
                }
            });
        }
        0
    }
}

#[cfg(not(target_os = "windows"))]
mod platform {
    use tao::event_loop::EventLoopProxy;

    use super::News;
    use crate::app::AppEvent;

    pub fn watch(_: isize, _: EventLoopProxy<AppEvent>) {}

    pub fn tell(_: News) {}
}

pub use platform::{tell, watch};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn news_survives_the_trip_as_a_number() {
        for news in ALL {
            assert_eq!(News::from_number(news as isize), Some(news));
        }
        assert_eq!(News::from_number(ALL.len() as isize), None);
        assert_eq!(News::from_number(-1), None);
    }
}
