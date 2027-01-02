//! Lets the open Nebula windows tell each other what changed. Each window is a program of its
//! own, and all of them share one folder of settings and one browser profile. That is also true
//! for the dev build, so the two builds listen to each other.

use std::{
    thread,
    time::{Duration, Instant},
};

use crate::{instance, userdata};

/// What another window did. Windows of different versions talk to each other during an update, so
/// a number is never changed or used again. A window ignores the ones it does not know.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum News {
    /// A setting was saved.
    Settings = 0,
    Background = 1,
    WeatherPlace = 2,
    /// The dock's notes or timer were saved.
    Cards = 3,
    /// Every other window of this build has to close, such as for an update.
    Quit = 4,
    /// The user locked Nebula.
    Lock = 5,
    /// The right PIN was entered.
    Unlock = 6,
    /// The shared login is about to be cleared, so the windows of both builds have to close.
    SignOut = 7,
}

const ALL: [News; 8] = [
    News::Settings,
    News::Background,
    News::WeatherPlace,
    News::Cards,
    News::Quit,
    News::Lock,
    News::Unlock,
    News::SignOut,
];

/// How long the other windows get to close.
const CLOSE_LIMIT: Duration = Duration::from_secs(5);
const CLOSE_LOOK_EVERY: Duration = Duration::from_millis(100);

impl News {
    fn from_number(number: isize) -> Option<Self> {
        ALL.into_iter().find(|news| *news as isize == number)
    }

    /// Whether it also matters to a window of the other build.
    fn is_for_both_builds(self) -> bool {
        self != News::Quit
    }
}

/// Closes every other window before the shared login is cleared. Left open, they would save
/// emptied data. Waits until they are gone, so call it off the UI thread.
pub fn close_others() {
    let have_closed = tell_until(CLOSE_LIMIT, instance::is_any_other_open, || {
        // Versions up to 2.3.0 only know the second one.
        tell(News::SignOut);
        tell(News::Quit);
    });
    if !have_closed {
        eprintln!("another Nebula window is still open");
    }
}

/// Tells at least once, and again while others are there: one that is still starting cannot hear
/// it yet. Returns whether they are gone.
fn tell_until(limit: Duration, has_others: impl Fn() -> bool, tell: impl Fn()) -> bool {
    let started = Instant::now();
    loop {
        tell();
        if !has_others() {
            return true;
        }
        if started.elapsed() >= limit {
            return false;
        }
        thread::sleep(CLOSE_LOOK_EVERY);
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
                ChangeWindowMessageFilterEx, GetPropW, PostMessageW, RegisterWindowMessageW,
                SetPropW, HWND_BROADCAST, MSGFLT_ALLOW,
            },
        },
    };

    use super::News;
    use crate::{app::AppEvent, elevation, instance, popups};

    const SUBCLASS_ID: usize = 0x4e43;

    thread_local! {
        /// The window procedure runs on the thread that set this, which is the event loop's.
        static PROXY: RefCell<Option<EventLoopProxy<AppEvent>>> = const { RefCell::new(None) };
    }

    fn report(what: &str) {
        let error = std::io::Error::last_os_error();
        eprintln!("could not {what} other Nebula windows: {error}");
    }

    /// The messages news travels in: this build's own, and the other build's. Zero, which would be
    /// any program's message, if Windows refused one.
    fn messages() -> [u32; 2] {
        static MESSAGES: OnceLock<[u32; 2]> = OnceLock::new();
        *MESSAGES.get_or_init(|| {
            let mut builds = ["Nebula", "NebulaDev"];
            if builds[0] != instance::name() {
                builds.reverse();
            }
            builds.map(|build| {
                let name: Vec<u16> = format!("{build}-news\0").encode_utf16().collect();
                // SAFETY: the name ends in a zero and outlives the call.
                let message = unsafe { RegisterWindowMessageW(name.as_ptr()) };
                if message == 0 {
                    report("set up news between");
                }
                message
            })
        })
    }

    /// Call once, from the event loop's thread.
    pub fn watch(window: isize, proxy: EventLoopProxy<AppEvent>) {
        PROXY.set(Some(proxy));
        // SAFETY: `window` is alive and belongs to this thread, and `on_message` is a plain
        // function that matches SUBCLASSPROC.
        unsafe {
            // Otherwise a window that runs as administrator would hear nothing from the others.
            // Any other window does, and keeps out programs with fewer rights, such as web pages.
            if elevation::is_elevated() {
                for message in messages().into_iter().filter(|message| *message != 0) {
                    let window = window as HWND;
                    if ChangeWindowMessageFilterEx(window, message, MSGFLT_ALLOW, null_mut()) == 0 {
                        report("hear");
                    }
                }
            }
            if SetWindowSubclass(window as HWND, Some(on_message), SUBCLASS_ID, 0) == 0 {
                report("listen to");
            }
            // Lets `count` find it. Any value but null.
            SetPropW(window as HWND, mark().as_ptr(), window as HWND);
        }
    }

    fn mark() -> Vec<u16> {
        format!("{}-window\0", instance::name())
            .encode_utf16()
            .collect()
    }

    /// How many Nebula windows are open, this one included.
    pub fn count() -> u32 {
        let mark = mark();
        // SAFETY: the name ends in a zero, and a window that is gone has no mark.
        let is_ours = |window: &HWND| unsafe { !GetPropW(*window, mark.as_ptr()).is_null() };
        popups::all_windows().iter().filter(|w| is_ours(w)).count() as u32
    }

    pub fn tell(news: News) {
        let [message, _] = messages();
        if message == 0 {
            return;
        }
        // SAFETY: posting plain numbers. Hidden windows get them too.
        unsafe {
            let me = GetCurrentProcessId() as WPARAM;
            if PostMessageW(HWND_BROADCAST, message, me, news as LPARAM) == 0 {
                report("tell");
            }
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
        let [own, other] = messages();
        if number == 0 || (number != own && number != other) {
            return DefSubclassProc(window, number, wparam, lparam);
        }
        let news = News::from_number(lparam).filter(|news| {
            wparam != GetCurrentProcessId() as WPARAM
                && (number == own || news.is_for_both_builds())
        });
        if let Some(news) = news {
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

    pub fn count() -> u32 {
        1
    }
}

pub use platform::{count, watch};

/// Tells the other windows. They read what was saved from the disk, so for that they are told once
/// it is there.
pub fn tell(news: News) {
    match news {
        News::Settings | News::Background | News::WeatherPlace | News::Cards => {
            userdata::after_saves(move || platform::tell(news));
        }
        News::Quit | News::SignOut | News::Lock | News::Unlock => platform::tell(news),
    }
}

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

    #[test]
    fn the_numbers_released_versions_use_never_change() {
        assert_eq!(ALL.map(|news| news as isize), [0, 1, 2, 3, 4, 5, 6, 7]);
        assert_eq!(News::from_number(4), Some(News::Quit));
    }

    #[test]
    fn quitting_one_build_leaves_the_other_open() {
        assert!(!News::Quit.is_for_both_builds());
        assert!(News::SignOut.is_for_both_builds() && News::Settings.is_for_both_builds());
    }

    #[test]
    fn others_are_told_until_they_are_gone_or_the_time_is_up() {
        use std::cell::Cell;
        let told = Cell::new(0);
        let tell = || told.set(told.get() + 1);
        assert!(tell_until(CLOSE_LIMIT, || false, tell));
        assert_eq!(told.replace(0), 1);
        assert!(tell_until(CLOSE_LIMIT, || told.get() < 3, tell));
        assert_eq!(told.replace(0), 3);
        assert!(!tell_until(Duration::from_millis(150), || true, tell));
        assert!(told.get() >= 2);
    }
}
