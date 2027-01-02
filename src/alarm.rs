//! Says when the dock's timer ends. The page cannot be relied on for that, as the browser slows
//! down the clocks of a page that is hidden.

use std::{
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// The end is a time of day, which waiting alone would miss if the PC sleeps or its clock is set.
const LOOK_EVERY: Duration = Duration::from_secs(20);

/// Milliseconds since 1970, as JavaScript counts.
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_millis() as u64)
}

/// Runs until every copy of it is gone.
#[derive(Clone)]
pub struct Alarm(Sender<Option<u64>>);

impl Alarm {
    /// `due` is called with the end that has come.
    pub fn start(due: impl FnMut(u64) + Send + 'static) -> Self {
        let (sender, ends) = mpsc::channel();
        thread::spawn(move || run(&ends, due));
        Self(sender)
    }

    /// Waits for `end` instead of any earlier one, or for nothing.
    pub fn set(&self, end: Option<u64>) {
        let _ = self.0.send(end);
    }
}

fn run(ends: &Receiver<Option<u64>>, mut due: impl FnMut(u64)) {
    let mut waiting: Option<u64> = None;
    loop {
        let update = match waiting {
            None => ends.recv().map_err(RecvTimeoutError::from),
            Some(end) => match end.saturating_sub(now_ms()) {
                // On a busy PC, the change that replaces this end may already be here.
                0 => match ends.try_recv() {
                    Ok(end) => Ok(end),
                    Err(_) => {
                        due(end);
                        waiting = None;
                        continue;
                    }
                },
                left => ends.recv_timeout(Duration::from_millis(left).min(LOOK_EVERY)),
            },
        };
        match update {
            Ok(end) => waiting = end,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_end_replaced_before_it_is_announced_is_dropped() {
        let (sender, ends) = mpsc::channel();
        for end in [Some(1), None, Some(2), Some(3)] {
            sender.send(end).unwrap();
        }
        drop(sender);
        let mut announced = Vec::new();
        run(&ends, |end| announced.push(end));
        assert_eq!(announced, [3]);
    }

    #[test]
    fn only_the_latest_end_is_announced() {
        let (sender, due) = mpsc::channel();
        let alarm = Alarm::start(move |end| sender.send(end).unwrap());
        let soon = now_ms() + 1000;
        alarm.set(Some(soon));
        alarm.set(None);
        let later = soon + 100;
        alarm.set(Some(later));
        assert_eq!(due.recv().unwrap(), later);
        assert!(now_ms() >= later);
        // One that is over already is announced at once.
        alarm.set(Some(1));
        assert_eq!(due.recv().unwrap(), 1);
        drop(alarm);
        assert!(due.recv().is_err());
    }
}
