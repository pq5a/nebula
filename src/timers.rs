//! Things to do later, kept by the event loop instead of a sleeping thread for each.

use std::{
    cell::RefCell,
    time::{Duration, Instant},
};

pub struct Timers<T>(RefCell<Vec<(Instant, T)>>);

impl<T> Timers<T> {
    pub fn new() -> Self {
        Self(RefCell::new(Vec::new()))
    }

    pub fn add(&self, delay: Duration, what: T) {
        self.0.borrow_mut().push((Instant::now() + delay, what));
    }

    /// When the next one is due.
    pub fn next(&self) -> Option<Instant> {
        self.0.borrow().iter().map(|(at, _)| *at).min()
    }

    /// Removes and returns everything that is due at `now`, in the order it became due.
    pub fn take_due(&self, now: Instant) -> Vec<T> {
        let mut list = self.0.borrow_mut();
        if list.iter().all(|(at, _)| *at > now) {
            return Vec::new();
        }
        let (mut due, later): (Vec<_>, Vec<_>) = list.drain(..).partition(|(at, _)| *at <= now);
        *list = later;
        due.sort_by_key(|(at, _)| *at);
        due.into_iter().map(|(_, what)| what).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_is_handed_out_once_and_in_order() {
        let timers = Timers::new();
        assert_eq!(timers.next(), None);
        let start = Instant::now();
        timers.add(Duration::from_secs(30), "last");
        timers.add(Duration::from_secs(20), "second");
        timers.add(Duration::from_secs(10), "first");
        assert!(timers.next().unwrap() >= start + Duration::from_secs(10));
        assert!(timers.take_due(start).is_empty());
        let now = Instant::now() + Duration::from_secs(20);
        assert_eq!(timers.take_due(now), ["first", "second"]);
        assert!(timers.take_due(now).is_empty());
        assert!(timers.next().unwrap() > now);
    }
}
