//! Keeps Nebula to one copy. Starting it again brings the window of the first one forward.

/// Set by a copy that starts another one to take its place, such as after an update.
pub const RESTART_VARIABLE: &str = "NEBULA_RESTART";

/// What a copy that was just started should do.
#[derive(Debug, PartialEq)]
pub enum Claim {
    Run,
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

    use super::{Claim, RESTART_VARIABLE};
    use crate::{app::AppEvent, flavor};

    /// How long a new copy waits for the one it replaces to close.
    const RESTART_LIMIT: u32 = 10_000;
    /// How long a second copy waits for the first to answer, or to finish closing.
    /// Opening the first window can take a while on a PC that is still starting.
    const ANSWER_LIMIT: u32 = 20_000;

    /// The dev build may run beside the public one.
    fn name() -> &'static str {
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
    pub(super) fn claim_named(name: &str, is_restart: bool, answer_limit: u32) -> Claim {
        // SAFETY: every handle is checked or refused by the call it is passed to.
        unsafe {
            let mutex = CreateMutexW(null(), 0, wide(name, "running").as_ptr());
            if mutex.is_null() {
                // Held by a copy of another user or an administrator, which cannot be asked.
                return Claim::Run;
            }
            let limit = if is_restart { RESTART_LIMIT } else { 0 };
            let result = WaitForSingleObject(mutex, limit);
            if matches!(result, WAIT_OBJECT_0 | WAIT_ABANDONED_0) {
                return Claim::Run;
            }
            if is_restart {
                // The old copy is stuck. Not starting would leave the user with nothing.
                return Claim::Run;
            }

            let answer = event(name, "shown");
            ResetEvent(answer);
            // This copy was just started by the user, so it may pass on the right to come forward.
            AllowSetForegroundWindow(ASFW_ANY);
            SetEvent(event(name, "show"));
            // The first copy may also be closing, which leaves its place to this one.
            let handles = [answer, mutex];
            const MUTEX_FREED: u32 = WAIT_OBJECT_0 + 1;
            const MUTEX_ABANDONED: u32 = WAIT_ABANDONED_0 + 1;
            match WaitForMultipleObjects(2, handles.as_ptr(), 0, answer_limit) {
                WAIT_OBJECT_0 => Claim::Shown,
                MUTEX_FREED | MUTEX_ABANDONED => Claim::Run,
                _ => Claim::NoAnswer,
            }
        }
    }

    /// Asks the first copy to show itself if there is one.
    /// Call from the main thread, before any other is started.
    pub fn claim() -> Claim {
        let is_restart = std::env::var_os(RESTART_VARIABLE).is_some();
        // Programs started from here must not take it for their own.
        std::env::remove_var(RESTART_VARIABLE);
        claim_named(name(), is_restart, ANSWER_LIMIT)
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

    pub(super) fn answer_named(name: &str) {
        // SAFETY: a null handle is refused.
        unsafe { SetEvent(event(name, "shown")) };
    }

    /// Lets the second copy close.
    pub fn answer() {
        answer_named(name());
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

    pub fn answer() {}
}

pub use platform::{answer, claim, listen};

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use std::{sync::mpsc, thread, time::Duration};

    use super::{
        platform::{answer_named, claim_named, wait_for_show},
        Claim,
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
            started.send(claim_named(&name, false, LIMIT)).unwrap();
            let _ = stopped.recv();
        });
        assert_eq!(is_started.recv().unwrap(), Claim::Run);
        (stop, copy)
    }

    #[test]
    fn a_second_copy_gives_way_once_the_first_answers() {
        let name = name("answer");
        let _first = first_copy(&name);
        let answering = {
            let name = name.clone();
            thread::spawn(move || {
                wait_for_show(&name);
                answer_named(&name);
            })
        };
        assert_eq!(claim_named(&name, false, LIMIT), Claim::Shown);
        answering.join().unwrap();
    }

    #[test]
    fn a_first_copy_that_is_stuck_is_noticed() {
        let name = name("stuck");
        let _first = first_copy(&name);
        assert_eq!(claim_named(&name, false, 50), Claim::NoAnswer);
    }

    #[test]
    fn a_copy_started_while_the_first_closes_takes_over() {
        for is_restart in [true, false] {
            let name = name(&format!("closing-{is_restart}"));
            let (stop, copy) = first_copy(&name);
            thread::spawn(move || {
                thread::sleep(Duration::from_millis(200));
                drop(stop);
            });
            let claim = claim_named(&name, is_restart, LIMIT);
            assert_eq!(claim, Claim::Run, "{is_restart}");
            copy.join().unwrap();
        }
    }
}
