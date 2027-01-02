//! Decides when Nebula gives memory back. Tuned so that going through many chats stays smooth and
//! Nebula stays small, so nothing here should make it happen more often.

use std::time::{Duration, Instant};

/// Starting Discord leaves a lot of memory behind, so that is given back soon after. More than
/// once, as on a slow PC or connection Discord is still starting the first time.
const STARTUP_TRIMS: [Duration; 3] = [
    Duration::from_secs(8),
    Duration::from_secs(10),
    Duration::from_secs(20),
];
pub const FIRST_LOOK: Duration = STARTUP_TRIMS[0];
const TRIM_EVERY: Duration = Duration::from_secs(5 * 60);
/// Opening many chats fills it up sooner than that, so it is also measured now and then. All
/// windows share one browser, which has this much for each of them.
const TRIM_ABOVE_BYTES: u64 = 420 * 1024 * 1024;
const LOOK_EVERY: Duration = Duration::from_secs(5);
/// What Discord really needs can be more than that, and must not be let go of over and over.
const TRIM_REST: Duration = Duration::from_secs(45);
/// Going through many chats at once gets above the limit within seconds, nearly all of it left
/// over. That is let go of without waiting for a pause, for as long as the mouse or keyboard is in
/// use. Discord has to load some of it again each time, so more often than this makes scrolling
/// cost more.
const BUSY_REST: Duration = Duration::from_secs(3);
const BUSY_IDLE: Duration = Duration::from_secs(5);
/// A call or stream fills it up by itself, so there it also happens while nobody touches anything.
/// Sound and video keep running, but it is done less often than for someone opening chats.
const LIVE_REST: Duration = Duration::from_secs(5);
const ACTIVE_LOOK_EVERY: Duration = Duration::from_secs(1);
/// When it fills up again at once this many times in a row, Discord really needs that much. Then
/// it is only let go of now and then, until it has once stayed low for a while.
const QUICK_MOST: usize = 40;
const LONG_REST: Duration = Duration::from_secs(10);
const CALM: Duration = Duration::from_secs(5);
/// Later ones wait for a pause this long in what the user is doing, so they do not get in the way.
const PAUSE: Duration = Duration::from_secs(3);
/// Someone who hardly stops only gets a short pause.
const PATIENCE: Duration = Duration::from_secs(60);
const SHORT_PAUSE: Duration = Duration::from_secs(1);
/// How long the browser gets to let go of memory before it may use it freely again.
const TRIM_TIME: Duration = Duration::from_secs(12);
/// Live video needs what it dropped again at once. This ends before the next one can start.
const LIVE_TRIM_TIME: Duration = Duration::from_secs(2);

/// What is going on right now.
#[derive(Clone, Copy)]
pub struct Status {
    pub now: Instant,
    /// How long ago the mouse or keyboard was last used, in any program.
    pub idle: Duration,
    pub is_foreground: bool,
    /// Whether a call or a stream is running.
    pub is_live: bool,
}

impl Status {
    /// Whether someone is using Nebula. Windows only tells when the mouse or keyboard was last
    /// used in any program, so a game or a browser in front must not count.
    fn is_busy(&self) -> bool {
        self.is_foreground && self.idle < BUSY_IDLE
    }

    fn is_active(&self) -> bool {
        self.is_busy() || self.is_live
    }

    /// How long to wait before checking again.
    pub fn look_every(&self) -> Duration {
        if self.is_active() {
            ACTIVE_LOOK_EVERY
        } else {
            LOOK_EVERY
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    /// Nothing to do. Check again after this long.
    Look(Duration),
    /// Find out how much memory is in use, which decides it.
    Measure,
    /// Give memory back now, for this long.
    Trim(Duration),
}

pub struct Schedule {
    /// When memory was last given back, and how often.
    last: Instant,
    trims: usize,
    /// How many times in a row memory was let go of and soon filled up again.
    quick: usize,
    /// Since when it should be given back again, while that waits for a pause.
    due_since: Option<Instant>,
}

impl Schedule {
    pub fn new(now: Instant) -> Self {
        Self {
            last: now,
            trims: 0,
            quick: 0,
            due_since: None,
        }
    }

    /// Names the last trim, so its end can tell whether there was another since.
    pub fn trims(&self) -> usize {
        self.trims
    }

    fn rested(&self, status: &Status) -> Duration {
        status.now.saturating_duration_since(self.last)
    }

    fn rest(&self, status: &Status) -> Duration {
        if self.quick >= QUICK_MOST {
            LONG_REST
        } else if status.is_busy() {
            BUSY_REST
        } else {
            LIVE_REST
        }
    }

    fn trim(&mut self, status: &Status) -> Step {
        self.last = status.now;
        self.trims += 1;
        self.due_since = None;
        Step::Trim(if status.is_live {
            LIVE_TRIM_TIME
        } else {
            TRIM_TIME
        })
    }

    pub fn check(&mut self, status: &Status) -> Step {
        let rested = self.rested(status);
        let startup = STARTUP_TRIMS.get(self.trims);
        if startup.is_some_and(|wait| rested >= *wait) {
            return self.trim(status);
        }
        // Nothing is left over yet while Discord is still loading for the first time.
        let is_early = self.trims == 0 || rested < self.rest(status);
        let can_wait = !status.is_active() && (startup.is_some() || rested < TRIM_REST);
        if is_early || can_wait {
            return Step::Look(status.look_every());
        }
        Step::Measure
    }

    /// `used` is what all `windows` of Nebula and their browser hold together, in bytes.
    pub fn on_measured(&mut self, status: &Status, used: u64, windows: u32) -> Step {
        let rested = self.rested(status);
        let is_above = used > TRIM_ABOVE_BYTES * u64::from(windows.max(1));
        if !is_above && rested >= CALM {
            self.quick = 0;
        }
        let look = Step::Look(status.look_every());
        if rested < self.rest(status) {
            return look;
        }
        if is_above && status.is_active() {
            self.quick += 1;
            return self.trim(status);
        }
        if self.trims < STARTUP_TRIMS.len() {
            return look;
        }
        if rested < TRIM_EVERY && (rested < TRIM_REST || !is_above) {
            self.due_since = None;
            return look;
        }
        let since = *self.due_since.get_or_insert(status.now);
        let pause = if status.now.saturating_duration_since(since) < PATIENCE {
            PAUSE
        } else {
            SHORT_PAUSE
        };
        // Nobody notices it in the background.
        if status.is_foreground && status.idle < pause {
            return Step::Look(pause - status.idle);
        }
        self.trim(status)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOW: u64 = TRIM_ABOVE_BYTES - 1;
    const HIGH: u64 = TRIM_ABOVE_BYTES + 1;

    /// Runs the schedule for a while and returns the second each trim happened at.
    fn run(
        seconds: u64,
        is_foreground: bool,
        idle: Duration,
        is_live: bool,
        used: impl Fn(Duration) -> u64,
    ) -> Vec<f64> {
        let start = Instant::now();
        let mut schedule = Schedule::new(start);
        let mut passed = FIRST_LOOK;
        let mut trims = Vec::new();
        while passed.as_secs() < seconds {
            let status = Status {
                now: start + passed,
                idle,
                is_foreground,
                is_live,
            };
            let mut step = schedule.check(&status);
            if step == Step::Measure {
                step = schedule.on_measured(&status, used(passed), 1);
            }
            passed += match step {
                Step::Look(wait) => wait,
                Step::Trim(_) => {
                    trims.push(passed.as_secs_f64());
                    status.look_every()
                }
                Step::Measure => unreachable!(),
            };
        }
        trims
    }

    fn rests(trims: &[f64]) -> Vec<f64> {
        trims.windows(2).map(|pair| pair[1] - pair[0]).collect()
    }

    #[test]
    fn a_window_in_use_slows_down_and_stays_slow() {
        let trims = run(1000, true, Duration::ZERO, false, |_| HIGH);
        let rests = rests(&trims);
        assert!(rests[..39].iter().all(|rest| *rest == 3.0), "{rests:?}");
        // It used to go back to quick ones after the first long rest.
        assert!(rests[41..].iter().all(|rest| *rest == 10.0), "{rests:?}");
    }

    #[test]
    fn a_call_slows_down_too() {
        let trims = run(1000, false, Duration::from_secs(900), true, |_| HIGH);
        let rests = rests(&trims);
        assert!(rests[2..39].iter().all(|rest| *rest == 5.0), "{rests:?}");
        assert!(rests[43..].iter().all(|rest| *rest == 10.0), "{rests:?}");
    }

    #[test]
    fn staying_low_for_a_while_ends_the_long_rests() {
        let used = |passed: Duration| match passed.as_secs() {
            400..=420 => LOW,
            _ => HIGH,
        };
        let trims = run(600, true, Duration::ZERO, false, used);
        let after: Vec<f64> = trims.into_iter().filter(|at| *at > 421.0).collect();
        assert!(rests(&after)[..30].iter().all(|rest| *rest == 3.0));
    }

    #[test]
    fn little_memory_is_left_alone_after_the_start() {
        let trims = run(290, true, Duration::ZERO, false, |_| LOW);
        assert_eq!(trims, [8.0, 18.0, 38.0]);
        // Nobody using it: every five minutes at most.
        let trims = run(1000, false, Duration::from_secs(900), false, |_| LOW);
        assert_eq!(trims.len(), 3 + 3, "{trims:?}");
    }

    #[test]
    fn a_trim_waits_for_a_pause_and_then_for_a_shorter_one() {
        let start = Instant::now();
        let mut schedule = Schedule::new(start);
        schedule.trims = STARTUP_TRIMS.len();
        let at = |seconds: u64, idle: u64| Status {
            now: start + Duration::from_secs(seconds),
            idle: Duration::from_secs(idle),
            is_foreground: true,
            is_live: false,
        };
        let look = schedule.on_measured(&at(301, 1), LOW, 1);
        assert_eq!(look, Step::Look(Duration::from_secs(2)));
        assert_eq!(
            schedule.on_measured(&at(362, 1), LOW, 1),
            Step::Trim(TRIM_TIME)
        );
    }

    #[test]
    fn live_video_gets_its_memory_back_before_the_next_trim() {
        assert!(LIVE_TRIM_TIME < BUSY_REST && LIVE_TRIM_TIME < LIVE_REST);
        let now = Instant::now();
        let mut schedule = Schedule::new(now);
        let status = Status {
            now: now + FIRST_LOOK,
            idle: Duration::ZERO,
            is_foreground: true,
            is_live: true,
        };
        assert_eq!(schedule.check(&status), Step::Trim(LIVE_TRIM_TIME));
    }

    #[test]
    fn each_window_may_use_as_much() {
        let start = Instant::now();
        let status = Status {
            now: start + Duration::from_secs(4),
            idle: Duration::ZERO,
            is_foreground: true,
            is_live: false,
        };
        let mut schedule = Schedule::new(start);
        schedule.trims = STARTUP_TRIMS.len();
        let step = schedule.on_measured(&status, HIGH * 2 - 2, 2);
        assert_eq!(step, Step::Look(ACTIVE_LOOK_EVERY));
        let step = schedule.on_measured(&status, HIGH * 2, 2);
        assert_eq!(step, Step::Trim(TRIM_TIME));
    }
}
