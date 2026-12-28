//! Decides what starting Nebula again does. One copy, the first, answers for all of them: it owns
//! the icon beside the clock. A copy started later opens another window, or gives way if the first
//! one was hidden and shows itself instead.

/// Set by a copy that starts another one to take its place, such as after an update.
pub const RESTART_VARIABLE: &str = "NEBULA_RESTART";
/// Set by a copy that was asked for another window.
pub const NEW_WINDOW_VARIABLE: &str = "NEBULA_NEW_WINDOW";

/// Why a copy was started.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Start {
    Normal,
    Restart,
    NewWindow,
}

/// What a copy that was just started should do.
#[derive(Debug, PartialEq)]
pub enum Claim {
    /// Run as the first copy.
    Run,
    /// Run as another window beside the first copy.
    RunExtra,
    /// Close, as the first copy has shown its window.
    Shown,
    /// Close and say so, as the first copy is stuck.
    NoAnswer,
}

#[cfg(target_os = "windows")]
mod platform {
    use std::{ptr::null, thread};

    use tao::event_loop::EventLoopProxy;
    use windows_sys::Win32::{
        Foundation::{HANDLE, WAIT_ABANDONED_0, WAIT_OBJECT_0},
        System::Threading::{
            CreateEventW, CreateMutexW, ResetEvent, SetEvent, WaitForMultipleObjects,
            WaitForSingleObject, INFINITE,
        },
        UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY},
    };

    use super::{Claim, Start, NEW_WINDOW_VARIABLE, RESTART_VARIABLE};
    use crate::{app::AppEvent, flavor};

    /// How long a new copy waits for the one it replaces to close.
    const RESTART_LIMIT: u32 = 10_000;
    /// How long a second copy waits for the first to answer, or to finish closing.
    /// Opening the first window can take a while on a PC that is still starting.
    const ANSWER_LIMIT: u32 = 20_000;

    /// The dev build may run beside the public one.
    pub fn name() -> &'static str {
        if flavor::CHECKS_FOR_UPDATES {
            "Nebula"
        } else {
            "NebulaDev"
        }
    }

    fn wide(name: &str, what: &str) -> Vec<u16> {
        format!("Local\\{name}-{what}\0").encode_utf16().collect()
    }

    /// Opens an event, or makes it. Each signal wakes one waiter.
    fn event(name: &str, what: &str) -> HANDLE {
        // SAFETY: the name ends in a zero and outlives the call.
        unsafe { CreateEventW(null(), 0, 0, wide(name, what).as_ptr()) }
    }

    /// The handles stay open for as long as the program does.
    pub(super) fn claim_named(name: &str, start: Start, answer_limit: u32) -> Claim {
        // SAFETY: every handle is checked or refused by the call it is passed to.
        unsafe {
            let mutex = CreateMutexW(null(), 0, wide(name, "running").as_ptr());
            if mutex.is_null() {
                // Held by a copy of another user or an administrator, which cannot be asked.
                return Claim::Run;
            }
            let limit = if start == Start::Restart {
                RESTART_LIMIT
            } else {
                0
            };
            let result = WaitForSingleObject(mutex, limit);
            if matches!(result, WAIT_OBJECT_0 | WAIT_ABANDONED_0) {
                return Claim::Run;
            }
            match start {
                // The old copy is stuck. Not starting would leave the user with nothing.
                Start::Restart => return Claim::Run,
                Start::NewWindow => return Claim::RunExtra,
                Start::Normal => {}
            }

            let answer = event(name, "shown");
            let go_ahead = event(name, "open");
            ResetEvent(answer);
            ResetEvent(go_ahead);
            // This copy was just started by the user, so it may pass on the right to come forward.
            AllowSetForegroundWindow(ASFW_ANY);
            SetEvent(event(name, "show"));
            // The first copy may also be closing, which leaves its place to this one.
            let handles = [answer, go_ahead, mutex];
            const GO_AHEAD: u32 = WAIT_OBJECT_0 + 1;
            const MUTEX_FREED: u32 = WAIT_OBJECT_0 + 2;
            const MUTEX_ABANDONED: u32 = WAIT_ABANDONED_0 + 2;
            match WaitForMultipleObjects(3, handles.as_ptr(), 0, answer_limit) {
                WAIT_OBJECT_0 => Claim::Shown,
                GO_AHEAD => Claim::RunExtra,
                MUTEX_FREED | MUTEX_ABANDONED => Claim::Run,
                _ => Claim::NoAnswer,
            }
        }
    }

    /// Asks the first copy what to do if there is one.
    /// Call from the main thread, before any other is started.
    pub fn claim() -> Claim {
        let start = if std::env::var_os(RESTART_VARIABLE).is_some() {
            Start::Restart
        } else if std::env::var_os(NEW_WINDOW_VARIABLE).is_some() {
            Start::NewWindow
        } else {
            Start::Normal
        };
        // Programs started from here must not take them for their own.
        std::env::remove_var(RESTART_VARIABLE);
        std::env::remove_var(NEW_WINDOW_VARIABLE);
        claim_named(name(), start, ANSWER_LIMIT)
    }

    /// Makes this window the first copy if that one has closed. Call from the main thread.
    pub fn take_over() -> bool {
        claim_named(name(), Start::NewWindow, 0) == Claim::Run
    }

    /// The lowest number, from 1, that no other extra window has. It is kept until this closes.
    /// Call from the main thread.
    pub fn window_number() -> i32 {
        const MAX: i32 = 20;
        (1..MAX)
            .find(|number| {
                let name = wide(name(), &format!("window-{number}"));
                // SAFETY: the name ends in a zero, and a null handle makes the wait fail.
                unsafe {
                    let mutex = CreateMutexW(null(), 0, name.as_ptr());
                    matches!(
                        WaitForSingleObject(mutex, 0),
                        WAIT_OBJECT_0 | WAIT_ABANDONED_0
                    )
                }
            })
            .unwrap_or(MAX)
    }

    /// Tells the app whenever another copy is started.
    pub fn listen(proxy: EventLoopProxy<AppEvent>) {
        thread::spawn(move || {
            let show = event(name(), "show");
            // SAFETY: a null handle makes the wait fail, which ends the thread.
            while unsafe { WaitForSingleObject(show, INFINITE) } == WAIT_OBJECT_0 {
                if proxy.send_event(AppEvent::SecondStart).is_err() {
                    return;
                }
            }
        });
    }

    pub(super) fn answer_named(name: &str, has_shown: bool) {
        let answer = if has_shown { "shown" } else { "open" };
        // SAFETY: a null handle is refused.
        unsafe { SetEvent(event(name, answer)) };
    }

    /// Lets the second copy close if this one showed itself, or open a window if not.
    pub fn answer(has_shown: bool) {
        answer_named(name(), has_shown);
    }

    #[cfg(test)]
    pub(super) fn wait_for_show(name: &str) {
        unsafe { WaitForSingleObject(event(name, "show"), 5_000) };
    }
}

#[cfg(not(target_os = "windows"))]
mod platform {
    use tao::event_loop::EventLoopProxy;

    use super::Claim;
    use crate::app::AppEvent;

    pub fn claim() -> Claim {
        Claim::Run
    }

    pub fn listen(_: EventLoopProxy<AppEvent>) {}

    pub fn answer(_: bool) {}

    pub fn name() -> &'static str {
        "Nebula"
    }

    pub fn take_over() -> bool {
        false
    }

    pub fn window_number() -> i32 {
        1
    }
}

pub use platform::{answer, claim, listen, name, take_over, window_number};

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use std::{sync::mpsc, thread, time::Duration};

    use super::{
        platform::{answer_named, claim_named, wait_for_show},
        Claim, Start,
    };

    const LIMIT: u32 = 5_000;

    fn name(test: &str) -> String {
        format!("NebulaTest-{}-{test}", std::process::id())
    }

    /// Runs a first copy on its own thread until the returned sender is dropped.
    fn first_copy(name: &str) -> (mpsc::Sender<()>, thread::JoinHandle<()>) {
        let (stop, stopped) = mpsc::channel::<()>();
        let (started, is_started) = mpsc::channel();
        let name = name.to_owned();
        let copy = thread::spawn(move || {
            started
                .send(claim_named(&name, Start::Normal, LIMIT))
                .unwrap();
            let _ = stopped.recv();
        });
        assert_eq!(is_started.recv().unwrap(), Claim::Run);
        (stop, copy)
    }

    #[test]
    fn a_second_copy_does_what_the_first_answers() {
        for (has_shown, expected) in [(true, Claim::Shown), (false, Claim::RunExtra)] {
            let name = name(&format!("answer-{has_shown}"));
            let _first = first_copy(&name);
            let answering = {
                let name = name.clone();
                thread::spawn(move || {
                    wait_for_show(&name);
                    answer_named(&name, has_shown);
                })
            };
            assert_eq!(claim_named(&name, Start::Normal, LIMIT), expected);
            answering.join().unwrap();
        }
    }

    #[test]
    fn a_new_window_never_waits_and_takes_over_once_the_first_is_gone() {
        let name = name("window");
        let (stop, copy) = first_copy(&name);
        assert_eq!(claim_named(&name, Start::NewWindow, 0), Claim::RunExtra);
        drop(stop);
        copy.join().unwrap();
        assert_eq!(claim_named(&name, Start::NewWindow, 0), Claim::Run);
    }

    #[test]
    fn a_first_copy_that_is_stuck_is_noticed() {
        let name = name("stuck");
        let _first = first_copy(&name);
        assert_eq!(claim_named(&name, Start::Normal, 50), Claim::NoAnswer);
    }

    #[test]
    fn a_copy_started_while_the_first_closes_takes_over() {
        for start in [Start::Restart, Start::Normal] {
            let name = name(&format!("closing-{start:?}"));
            let (stop, copy) = first_copy(&name);
            thread::spawn(move || {
                thread::sleep(Duration::from_millis(200));
                drop(stop);
            });
            let claim = claim_named(&name, start, LIMIT);
            assert_eq!(claim, Claim::Run, "{start:?}");
            copy.join().unwrap();
        }
    }
}
