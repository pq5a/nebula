//! Decides when a window locks and unlocks, so that several windows and the icon beside the clock
//! always end up agreeing. Nothing here touches a window.

/// What a window shows in place of Discord.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shown {
    /// Nothing, so Discord can be used.
    Discord,
    /// The lock screen, or it is about to.
    Lock,
    /// The lock screen, which opens as soon as its animation ends.
    Opening,
    /// The screen to change or remove the PIN, which asks for the old one first.
    AsksOldPin,
    /// The screen to choose a PIN.
    ChoosesPin,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    Stay,
    Lock,
    /// Show Discord again.
    Open,
}

/// Every window on screen that is not locked says so to the others. A hidden one never does: for
/// the user it is closed.
pub fn counts_as_unlocked(is_visible: bool, shown: Shown) -> bool {
    is_visible && shown != Shown::Lock
}

/// For a window that was just hidden, or is about to be shown again. `is_any_unlocked` is about
/// the other windows then, as this one does not count.
pub fn follow(has_pin: bool, is_any_unlocked: bool, shown: Shown) -> Step {
    match shown {
        Shown::Lock if !has_pin || is_any_unlocked => Step::Open,
        Shown::Lock => Step::Stay,
        _ if has_pin && !is_any_unlocked => Step::Lock,
        _ => Step::Stay,
    }
}

/// The user locked Nebula, here or in another window.
pub fn on_lock(has_pin: bool, shown: Shown) -> Step {
    // A right PIN that was entered just before does not count any more.
    if has_pin && shown != Shown::Lock {
        Step::Lock
    } else {
        Step::Stay
    }
}

/// The right PIN was entered in another window.
pub fn on_unlock(is_visible: bool, is_any_unlocked: bool, shown: Shown) -> Step {
    // A hidden window asks by itself when it comes back.
    if is_visible && is_any_unlocked && shown == Shown::Lock {
        Step::Open
    } else {
        Step::Stay
    }
}

/// Another window changed a setting. Without a PIN no screen that asks for it could be left.
pub fn on_settings(has_pin: bool, shown: Shown) -> Step {
    if !has_pin && matches!(shown, Shown::Lock | Shown::AsksOldPin) {
        Step::Open
    } else {
        Step::Stay
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Copy)]
    struct TestWindow {
        is_visible: bool,
        shown: Shown,
        is_marked: bool,
    }

    /// Several windows, which do with each step what the app does.
    struct Desk {
        has_pin: bool,
        windows: Vec<TestWindow>,
    }

    impl Desk {
        fn new(has_pin: bool, count: usize) -> Self {
            let window = TestWindow {
                is_visible: true,
                shown: Shown::Discord,
                is_marked: true,
            };
            Self {
                has_pin,
                windows: vec![window; count],
            }
        }

        fn is_any_unlocked(&self) -> bool {
            self.windows.iter().any(|window| window.is_marked)
        }

        fn take(&mut self, window: usize, step: Step) {
            let window = &mut self.windows[window];
            match step {
                Step::Stay => {}
                Step::Lock => window.shown = Shown::Lock,
                Step::Open => window.shown = Shown::Discord,
            }
            window.is_marked = counts_as_unlocked(window.is_visible, window.shown);
        }

        fn hide(&mut self, window: usize) {
            self.windows[window].is_visible = false;
            self.take(window, Step::Stay);
            let step = follow(
                self.has_pin,
                self.is_any_unlocked(),
                self.windows[window].shown,
            );
            self.take(window, step);
        }

        fn show(&mut self, window: usize) {
            let step = follow(
                self.has_pin,
                self.is_any_unlocked(),
                self.windows[window].shown,
            );
            self.take(window, step);
            self.windows[window].is_visible = true;
            self.take(window, Step::Stay);
        }

        fn open_another(&mut self) -> usize {
            let shown = if self.has_pin && !self.is_any_unlocked() {
                Shown::Lock
            } else {
                Shown::Discord
            };
            self.windows.push(TestWindow {
                is_visible: true,
                shown,
                is_marked: shown == Shown::Discord,
            });
            self.windows.len() - 1
        }

        fn set_pin(&mut self, has_pin: bool) {
            self.has_pin = has_pin;
            for window in 0..self.windows.len() {
                let step = on_settings(has_pin, self.windows[window].shown);
                self.take(window, step);
            }
        }

        fn lock(&mut self) {
            for window in 0..self.windows.len() {
                let step = on_lock(self.has_pin, self.windows[window].shown);
                self.take(window, step);
            }
        }

        /// The right PIN in `window`, before its animation ends.
        fn enter_pin(&mut self, window: usize) {
            self.windows[window].shown = Shown::Opening;
            self.take(window, Step::Stay);
            for other in (0..self.windows.len()).filter(|other| *other != window) {
                let TestWindow {
                    is_visible, shown, ..
                } = self.windows[other];
                let step = on_unlock(is_visible, self.is_any_unlocked(), shown);
                self.take(other, step);
            }
        }

        fn shown(&self) -> Vec<Shown> {
            self.windows.iter().map(|window| window.shown).collect()
        }
    }

    #[test]
    fn a_pin_set_while_a_window_is_hidden_locks_it() {
        let mut desk = Desk::new(false, 1);
        desk.hide(0);
        assert!(!desk.is_any_unlocked());
        let second = desk.open_another();
        desk.set_pin(true);
        desk.windows.remove(second);
        assert!(!desk.is_any_unlocked());
        desk.show(0);
        assert_eq!(desk.shown(), [Shown::Lock]);
        assert!(!desk.is_any_unlocked());
    }

    #[test]
    fn a_pin_removed_elsewhere_opens_a_hidden_window() {
        let mut desk = Desk::new(true, 1);
        desk.hide(0);
        let second = desk.open_another();
        assert_eq!(desk.shown(), [Shown::Lock, Shown::Lock]);
        desk.enter_pin(second);
        desk.set_pin(false);
        desk.windows.remove(second);
        desk.show(0);
        assert_eq!(desk.shown(), [Shown::Discord]);
        // Even if it never heard of the change.
        assert_eq!(follow(false, false, Shown::Lock), Step::Open);
    }

    #[test]
    fn locking_during_the_unlock_animation_locks_every_window() {
        let mut desk = Desk::new(true, 2);
        desk.lock();
        desk.enter_pin(0);
        assert_eq!(desk.shown(), [Shown::Opening, Shown::Discord]);
        desk.lock();
        assert_eq!(desk.shown(), [Shown::Lock, Shown::Lock]);
        assert!(!desk.is_any_unlocked());
    }

    #[test]
    fn a_hidden_window_opens_with_the_others_only_once_it_is_back() {
        let mut desk = Desk::new(true, 2);
        desk.hide(0);
        // The second one is still open, so the first stays as it is until it comes back.
        assert_eq!(desk.shown(), [Shown::Discord, Shown::Discord]);
        desk.lock();
        desk.enter_pin(1);
        assert_eq!(desk.shown(), [Shown::Lock, Shown::Opening]);
        desk.show(0);
        assert_eq!(desk.shown()[0], Shown::Discord);
    }

    #[test]
    fn hiding_during_the_unlock_animation_asks_again() {
        let mut desk = Desk::new(true, 1);
        desk.lock();
        desk.enter_pin(0);
        desk.hide(0);
        desk.show(0);
        assert_eq!(desk.shown(), [Shown::Lock]);
    }

    #[test]
    fn screens_about_the_pin_close_only_when_they_have_to() {
        assert_eq!(on_settings(false, Shown::AsksOldPin), Step::Open);
        assert_eq!(on_settings(true, Shown::AsksOldPin), Step::Stay);
        assert_eq!(on_settings(false, Shown::ChoosesPin), Step::Stay);
        assert_eq!(on_settings(false, Shown::Opening), Step::Stay);
        assert_eq!(on_lock(true, Shown::ChoosesPin), Step::Lock);
        assert_eq!(on_lock(false, Shown::Discord), Step::Stay);
        assert_eq!(on_lock(true, Shown::Lock), Step::Stay);
    }
}
