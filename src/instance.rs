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
    use std::{
        os::windows::io::AsRawHandle,
        process::Child,
        sync::{
            atomic::{AtomicU32, Ordering},
            OnceLock,
        },
        thread,
        time::Duration,
    };

    use tao::event_loop::EventLoopProxy;
    use windows_sys::Win32::{
        Foundation::{CloseHandle, HANDLE, WAIT_ABANDONED_0, WAIT_OBJECT_0},
        Security::{
            Authorization::{
                ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
            },
            SECURITY_ATTRIBUTES,
        },
        System::Threading::{
            CreateEventW, CreateMutexW, OpenEventW, OpenMutexW, ReleaseMutex, ResetEvent, SetEvent,
            WaitForMultipleObjects, WaitForSingleObject, EVENT_MODIFY_STATE, INFINITE,
            MUTEX_MODIFY_STATE, SYNCHRONIZATION_SYNCHRONIZE,
        },
        UI::WindowsAndMessaging::{
            AllowSetForegroundWindow, GetSystemMetrics, ASFW_ANY, SM_SHUTTINGDOWN,
        },
    };

    use super::{Claim, Start, NEW_WINDOW_VARIABLE, RESTART_VARIABLE};
    use crate::{app::AppEvent, flavor};

    /// How long a new copy waits for the one it replaces to close.
    const RESTART_LIMIT: u32 = 10_000;
    /// How long a second copy waits for the first to answer, or to finish closing.
    /// Opening the first window can take a while on a PC that is still starting.
    const ANSWER_LIMIT: u32 = 20_000;
    const LISTEN_RETRY_DELAY: Duration = Duration::from_secs(5);

    /// Every open copy of either build has a number of its own up to this.
    const MAX_COPIES: u32 = 64;
    /// Both builds use the same login, so they count each other's copies.
    const COPY_NAME: &str = "Nebula";
    /// The number of this copy, or zero while it has none.
    static COPY: AtomicU32 = AtomicU32::new(0);

    /// The event to signal once this copy has shown that it works.
    static READY_NAME: OnceLock<String> = OnceLock::new();

    /// The dev build may run beside the public one.
    pub fn name() -> &'static str {
        if flavor::IS_DEV {
            "NebulaDev"
        } else {
            "Nebula"
        }
    }

    fn wide(name: &str, what: &str) -> Vec<u16> {
        format!("Local\\{name}-{what}\0").encode_utf16().collect()
    }

    /// Lets copies with and without administrator rights use each other's mutexes and events.
    /// Only programs in the same sign-in can see them. Null, which is Windows' own choice, if
    /// that cannot be set.
    fn shared() -> *const SECURITY_ATTRIBUTES {
        /// Everything for the system, administrators and whoever is signed in, from programs
        /// that are not held back, as web pages are.
        const RIGHTS: &str = "D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;IU)S:(ML;;NW;;;ME)\0";
        static SHARED: OnceLock<usize> = OnceLock::new();
        *SHARED.get_or_init(|| {
            let text: Vec<u16> = RIGHTS.encode_utf16().collect();
            let mut descriptor = std::ptr::null_mut();
            // SAFETY: the text ends in a zero, and `descriptor` takes the result.
            let is_made = unsafe {
                ConvertStringSecurityDescriptorToSecurityDescriptorW(
                    text.as_ptr(),
                    SDDL_REVISION_1,
                    &mut descriptor,
                    std::ptr::null_mut(),
                )
            } != 0;
            if !is_made {
                return 0;
            }
            // Both are needed for as long as the program runs.
            Box::into_raw(Box::new(SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: descriptor,
                bInheritHandle: 0,
            })) as usize
        }) as *const SECURITY_ATTRIBUTES
    }

    /// Opens an event, or makes it. Each signal wakes one waiter.
    fn event(name: &str, what: &str) -> HANDLE {
        let name = wide(name, what);
        // SAFETY: the name ends in a zero and outlives the calls.
        unsafe {
            let event = CreateEventW(shared(), 0, 0, name.as_ptr());
            if !event.is_null() {
                return event;
            }
            // Made by a copy that did not share it fully.
            OpenEventW(
                EVENT_MODIFY_STATE | SYNCHRONIZATION_SYNCHRONIZE,
                0,
                name.as_ptr(),
            )
        }
    }

    /// Opens a mutex, or makes it.
    fn mutex(name: &str, what: &str) -> HANDLE {
        let name = wide(name, what);
        // SAFETY: the name ends in a zero and outlives the calls.
        unsafe {
            let mutex = CreateMutexW(shared(), 0, name.as_ptr());
            if !mutex.is_null() {
                return mutex;
            }
            // Made by a copy that did not share it fully. Waiting for it may still be allowed.
            OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, 0, name.as_ptr())
        }
    }

    fn close(handle: HANDLE) {
        if !handle.is_null() {
            // SAFETY: only called with handles that were opened here and are not used again.
            unsafe { CloseHandle(handle) };
        }
    }

    /// Takes the mutex if nobody has it. It then belongs to this thread.
    fn take(mutex: HANDLE) -> bool {
        // SAFETY: a null handle makes the wait fail.
        let result = unsafe { WaitForSingleObject(mutex, 0) };
        matches!(result, WAIT_OBJECT_0 | WAIT_ABANDONED_0)
    }

    /// Takes the mutex as soon as it is free, and keeps it until the program ends. Otherwise the
    /// next copy that is started would take it, and act as the first one too.
    fn hold_once_free(mutex: HANDLE) {
        let mutex = mutex as usize;
        thread::spawn(move || {
            // SAFETY: the handle stays open. The mutex would be let go of if this thread ended.
            let result = unsafe { WaitForSingleObject(mutex as HANDLE, INFINITE) };
            if matches!(result, WAIT_OBJECT_0 | WAIT_ABANDONED_0) {
                loop {
                    thread::park();
                }
            }
        });
    }

    /// The handles stay open for as long as the program does, except for the ones that are of no
    /// more use.
    pub(super) fn claim_named(name: &str, start: Start, answer_limit: u32) -> Claim {
        // SAFETY: every handle is checked or refused by the call it is passed to.
        unsafe {
            let mutex = mutex(name, "running");
            if mutex.is_null() {
                // Held by a copy that cannot be asked.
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
                Start::Restart => {
                    hold_once_free(mutex);
                    return Claim::Run;
                }
                Start::NewWindow => {
                    close(mutex);
                    return Claim::RunExtra;
                }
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
        let claim = claim_named(name(), start, ANSWER_LIMIT);
        if matches!(claim, Claim::Run | Claim::RunExtra) {
            COPY.store(join_named(COPY_NAME), Ordering::Relaxed);
        }
        claim
    }

    /// Gives this copy the lowest free number, which it keeps until it closes, and returns it.
    /// Call from the main thread.
    pub(super) fn join_named(name: &str) -> u32 {
        let number = (1..=MAX_COPIES).find(|number| {
            let mutex = mutex(name, &format!("copy-{number}"));
            let is_mine = take(mutex);
            if !is_mine {
                close(mutex);
            }
            is_mine
        });
        number.unwrap_or(0)
    }

    /// Whether any copy is open besides number `mine`, even one that has no window yet.
    pub(super) fn has_others(name: &str, mine: u32) -> bool {
        (1..=MAX_COPIES)
            .filter(|number| *number != mine)
            .any(|number| {
                let name = wide(name, &format!("copy-{number}"));
                // SAFETY: the name ends in a zero, and a mutex that was taken is let go of again.
                unsafe {
                    let access = SYNCHRONIZATION_SYNCHRONIZE | MUTEX_MODIFY_STATE;
                    let mutex = OpenMutexW(access, 0, name.as_ptr());
                    if mutex.is_null() {
                        return false;
                    }
                    let is_free = take(mutex);
                    if is_free {
                        ReleaseMutex(mutex);
                    }
                    close(mutex);
                    !is_free
                }
            })
    }

    /// Whether another copy of either build is open.
    pub fn is_any_other_open() -> bool {
        has_others(COPY_NAME, COPY.load(Ordering::Relaxed))
    }

    /// Makes this window the first copy if that one has closed. Call from the main thread.
    pub fn take_over() -> bool {
        claim_named(name(), Start::NewWindow, 0) == Claim::Run
    }

    /// The lowest number, from 1, that no other extra window has. It is kept until this closes.
    /// With very many windows the numbers start over. Call from the main thread.
    pub fn window_number() -> i32 {
        const MAX: i32 = 200;
        let number = (1..MAX).find(|number| {
            let mutex = mutex(name(), &format!("window-{number}"));
            let is_mine = take(mutex);
            if !is_mine {
                close(mutex);
            }
            is_mine
        });
        wrapped(number.unwrap_or(MAX))
    }

    /// From 1 to 20, so that a window is never moved too far from the first one.
    pub(super) fn wrapped(number: i32) -> i32 {
        const PLACES: i32 = 20;
        (number - 1) % PLACES + 1
    }

    /// Tells the app whenever another copy is started.
    pub fn listen(proxy: EventLoopProxy<AppEvent>) {
        thread::spawn(move || loop {
            let show = event(name(), "show");
            // SAFETY: a null handle makes the wait fail.
            while unsafe { WaitForSingleObject(show, INFINITE) } == WAIT_OBJECT_0 {
                if proxy.send_event(AppEvent::SecondStart).is_err() {
                    return;
                }
            }
            let error = std::io::Error::last_os_error();
            eprintln!("could not listen for another copy of Nebula: {error}");
            close(show);
            thread::sleep(LISTEN_RETRY_DELAY);
        });
    }

    pub(super) fn answer_named(name: &str, has_shown: bool) {
        let answer = if has_shown { "shown" } else { "open" };
        let event = event(name, answer);
        // SAFETY: a null handle is refused.
        unsafe { SetEvent(event) };
        // The copy that waits for it has it open too, so the signal stays.
        close(event);
    }

    /// Lets the second copy close if this one showed itself, or open a window if not.
    pub fn answer(has_shown: bool) {
        answer_named(name(), has_shown);
    }

    /// Lets a program this one starts bring its window forward. The user just clicked here.
    pub fn let_others_come_forward() {
        // SAFETY: passes a plain number.
        unsafe { AllowSetForegroundWindow(ASFW_ANY) };
    }

    /// Whether the user is signing out, which ends every program.
    pub fn is_windows_closing() -> bool {
        // SAFETY: passes a plain number.
        unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) != 0 }
    }

    /// An event that a copy this one starts signals once it works.
    pub struct Ready {
        event: HANDLE,
        name: String,
    }

    impl Ready {
        pub fn new() -> Option<Self> {
            static MADE: AtomicU32 = AtomicU32::new(0);
            let number = MADE.fetch_add(1, Ordering::Relaxed);
            let name = format!("Nebula-ready-{}-{number}", std::process::id());
            let event = event(&name, "event");
            (!event.is_null()).then_some(Self { event, name })
        }

        pub fn name(&self) -> &str {
            &self.name
        }

        /// Waits for the signal or for the program to close, and returns whether the signal came.
        pub fn comes_before_exit(&self, child: &Child) -> bool {
            let handles = [self.event, child.as_raw_handle() as HANDLE];
            // SAFETY: both handles stay open during the call. With both true, the first one counts.
            let result = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE) };
            result == WAIT_OBJECT_0
        }
    }

    impl Drop for Ready {
        fn drop(&mut self) {
            close(self.event);
        }
    }

    /// Notes which event the copy that started this one waits for.
    pub fn set_ready_name(name: String) {
        let _ = READY_NAME.set(name);
    }

    /// Tells the copy that started this one that it works, if that one waits for it.
    pub fn say_ready() {
        if let Some(name) = READY_NAME.get() {
            signal(name);
        }
    }

    pub fn signal(name: &str) {
        let name = wide(name, "event");
        // SAFETY: the name ends in a zero, and a missing event gives a null handle.
        unsafe {
            let event = OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr());
            if !event.is_null() {
                SetEvent(event);
                close(event);
            }
        }
    }

    #[cfg(test)]
    pub(super) fn wait_for_show(name: &str) {
        // SAFETY: a null handle makes the wait fail.
        unsafe { WaitForSingleObject(event(name, "show"), 5_000) };
    }

    #[cfg(test)]
    pub(super) fn hold_later(name: &str) {
        hold_once_free(mutex(name, "running"));
    }

    #[cfg(test)]
    pub(super) fn can_share() -> bool {
        !shared().is_null()
    }

    #[cfg(test)]
    pub(super) fn is_free(name: &str) -> bool {
        // SAFETY: the name ends in a zero, and a mutex that was taken is let go of again.
        unsafe {
            let mutex = mutex(name, "running");
            let is_free = take(mutex);
            if is_free {
                ReleaseMutex(mutex);
            }
            close(mutex);
            is_free
        }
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

pub use platform::{
    answer, claim, is_any_other_open, is_windows_closing, let_others_come_forward, listen, name,
    say_ready, set_ready_name, take_over, window_number, Ready,
};

#[cfg(test)]
pub use platform::signal;

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use std::{sync::mpsc, thread, time::Duration};

    use super::{
        platform::{
            answer_named, can_share, claim_named, has_others, is_free, join_named, wait_for_show,
            wrapped,
        },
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
    fn a_restarted_copy_takes_the_place_of_a_stuck_one_later() {
        let name = name("late");
        let (stop, copy) = first_copy(&name);
        // As after its limit, which is too long for a test.
        super::platform::hold_later(&name);
        assert!(!is_free(&name));
        drop(stop);
        copy.join().unwrap();
        thread::sleep(Duration::from_millis(300));
        assert!(!is_free(&name));
        assert_eq!(claim_named(&name, Start::NewWindow, 0), Claim::RunExtra);
    }

    #[test]
    fn other_copies_are_counted_until_they_close() {
        let name = name("count");
        let mine = join_named(&name);
        assert_eq!(mine, 1);
        assert!(!has_others(&name, mine));
        let (stop, stopped) = mpsc::channel::<()>();
        let (joined, has_joined) = mpsc::channel();
        let other = {
            let name = name.clone();
            thread::spawn(move || {
                joined.send(join_named(&name)).unwrap();
                let _ = stopped.recv();
            })
        };
        assert_eq!(has_joined.recv().unwrap(), 2);
        assert!(has_others(&name, mine));
        drop(stop);
        other.join().unwrap();
        assert!(!has_others(&name, mine));
    }

    #[test]
    fn windows_past_the_twentieth_start_over() {
        assert_eq!([1, 20, 21, 41].map(wrapped), [1, 20, 1, 1]);
    }

    #[test]
    fn administrators_and_others_share_the_same_names() {
        assert!(can_share());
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
