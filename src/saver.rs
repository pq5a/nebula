//! Saves what the dock and the background picture hand over, on one thread of its own, as a
//! busy disk would freeze the window.

use std::{
    io,
    path::Path,
    sync::{
        mpsc::{self, Sender},
        Arc, Mutex, MutexGuard,
    },
    thread,
    time::Duration,
};

use serde_json::Value;

use crate::{
    dock::{self, MAX_NOTES_CHARS, NOTES_KEY, TIMER_KEY},
    userdata,
};

/// A disk that hangs must not keep Nebula from closing. Longer than another window can hold up
/// a save.
const FLUSH_LIMIT: Duration = Duration::from_secs(6);
/// Names the lock the windows take turns with, which is `dock-cards.lock`.
const CARDS_FILE: &str = "dock-cards";

type Job = Box<dyn FnOnce() + Send>;

/// Notes as the user left them, and the ones they were typed over.
#[derive(Clone, Debug, PartialEq)]
pub struct Notes {
    pub base: String,
    pub text: String,
}

#[derive(Default)]
struct State {
    /// Kept until they are on the disk, so closing the dock does not lose them.
    notes: Option<Notes>,
    is_closed: bool,
    /// Jobs that were handed over and are not done.
    waiting: usize,
}

#[derive(Clone)]
pub struct Saver {
    jobs: Sender<Job>,
    state: Arc<Mutex<State>>,
}

/// What came of saving notes.
#[derive(Debug, PartialEq)]
pub struct Saved {
    /// The notes as the page sent them.
    pub sent: String,
    /// What is saved now, which also has what another window wrote meanwhile.
    pub result: Result<String, String>,
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(|e| e.into_inner())
}

impl Saver {
    pub fn start() -> Self {
        let (jobs, queue) = mpsc::channel::<Job>();
        thread::spawn(move || queue.into_iter().for_each(|job| job()));
        Self {
            jobs,
            state: Arc::default(),
        }
    }

    /// Runs `job` after every one before it.
    pub fn run(&self, job: impl FnOnce() + Send + 'static) {
        let state = self.state.clone();
        lock(&self.state).waiting += 1;
        let _ = self.jobs.send(Box::new(move || {
            let is_closed = lock(&state).is_closed;
            if !is_closed {
                job();
            }
            lock(&state).waiting -= 1;
        }));
    }

    /// Whether something is still to be saved, so the disk has older values.
    pub fn is_busy(&self) -> bool {
        lock(&self.state).waiting > 0
    }

    /// Saves notes, and hands what came of it to `done`. Ones that could not be saved are kept,
    /// and tried again with the next ones.
    pub fn save_notes(
        &self,
        data_dir: &Path,
        notes: Notes,
        done: impl FnOnce(Saved) + Send + 'static,
    ) {
        {
            let mut state = lock(&self.state);
            if state.is_closed {
                return;
            }
            state.notes = Some(match state.notes.take() {
                Some(waiting) => follow(waiting, notes),
                None => notes,
            });
        }
        let (state, data_dir) = (self.state.clone(), data_dir.to_path_buf());
        self.run(move || {
            if let Some(saved) = save_waiting(&state, &data_dir) {
                done(saved);
            }
        });
    }

    /// Notes that are not on the disk yet.
    pub fn unsaved_notes(&self) -> Option<String> {
        lock(&self.state)
            .notes
            .as_ref()
            .map(|notes| notes.text.clone())
    }

    /// Returns once everything handed over so far is done.
    pub fn flush(&self) {
        let (sender, done) = mpsc::channel();
        let _ = self.jobs.send(Box::new(move || {
            let _ = sender.send(());
        }));
        let _ = done.recv_timeout(FLUSH_LIMIT);
    }

    /// Flushes, and tries once more to save notes that were refused. Says whether any are lost.
    pub fn finish(&self, data_dir: &Path) -> bool {
        self.flush();
        if self.unsaved_notes().is_some() {
            let (state, data_dir) = (self.state.clone(), data_dir.to_path_buf());
            self.run(move || {
                save_waiting(&state, &data_dir);
            });
            self.flush();
        }
        self.unsaved_notes().is_some()
    }

    /// Refuses everything from now on. Nothing is written after this returns.
    pub fn close(&self) {
        let mut state = lock(&self.state);
        state.is_closed = true;
        state.notes = None;
        drop(state);
        self.flush();
    }
}

/// Puts newer notes of this window in place of ones that still wait.
fn follow(waiting: Notes, newer: Notes) -> Notes {
    let text = if newer.base == waiting.text {
        newer.text
    } else {
        merge(&newer.base, &waiting.text, &newer.text)
    };
    Notes {
        base: waiting.base,
        text,
    }
}

fn save_waiting(state: &Mutex<State>, data_dir: &Path) -> Option<Saved> {
    let notes = lock(state).notes.clone()?;
    let result = write_notes(data_dir, &notes);
    if result.is_ok() {
        let mut state = lock(state);
        // Typed meanwhile, and not saved yet.
        state.notes = state
            .notes
            .take()
            .filter(|waiting| waiting.text != notes.text)
            .map(|waiting| Notes {
                base: notes.text.clone(),
                text: waiting.text,
            });
    }
    Some(Saved {
        sent: notes.text,
        result,
    })
}

fn saved_notes(data_dir: &Path) -> io::Result<String> {
    let saved = userdata::try_get(data_dir, NOTES_KEY)?;
    Ok(saved
        .and_then(|text| dock::parse_notes(&text))
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default())
}

/// Saves the notes together with what another window wrote since `base`.
fn write_notes(data_dir: &Path, notes: &Notes) -> Result<String, String> {
    let failed = |e: io::Error| format!("Not saved yet: {e}");
    std::fs::create_dir_all(data_dir).map_err(failed)?;
    let _lock = userdata::lock(&data_dir.join(CARDS_FILE)).map_err(failed)?;
    let saved = saved_notes(data_dir).map_err(failed)?;
    let text = merge(&notes.base, &saved, &notes.text);
    if text.chars().count() > MAX_NOTES_CHARS {
        return Err(
            "Not saved yet: another window added notes too, and both do not fit. Shorten these."
                .into(),
        );
    }
    if text != saved {
        let value = Value::from(text.as_str()).to_string();
        userdata::set(data_dir, NOTES_KEY, &value).map_err(failed)?;
    }
    Ok(text)
}

/// Saves the timer as `dock::parse_timer` returns it.
pub fn save_timer(data_dir: &Path, timer: &str) -> io::Result<()> {
    std::fs::create_dir_all(data_dir)?;
    let _lock = userdata::lock(&data_dir.join(CARDS_FILE))?;
    userdata::set(data_dir, TIMER_KEY, timer)
}

/// Marks the saved timer as done if it is still the one that ends at `end`. Only one window
/// gets to do that, and that one sounds the alarm.
pub fn finish_timer(data_dir: &Path, end: u64) -> io::Result<bool> {
    let _lock = userdata::lock(&data_dir.join(CARDS_FILE))?;
    let saved = userdata::try_get(data_dir, TIMER_KEY)?
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .filter(|timer| dock::timer_end(timer) == Some(end));
    let Some(timer) = saved else {
        return Ok(false);
    };
    let done = serde_json::json!({ "mode": "done", "total": timer["total"] });
    userdata::set(data_dir, TIMER_KEY, &done.to_string())?;
    Ok(true)
}

/// The one stretch of `base` that differs in `text`: where it starts and ends, and what is
/// there instead.
fn change<'a>(base: &[char], text: &'a [char]) -> (usize, usize, &'a [char]) {
    let same = |(a, b): &(&char, &char)| a == b;
    let start = base.iter().zip(text).take_while(same).count();
    let most = base.len().min(text.len()) - start;
    let tail = base
        .iter()
        .rev()
        .zip(text.iter().rev())
        .take(most)
        .take_while(same)
        .count();
    (start, base.len() - tail, &text[start..text.len() - tail])
}

/// The saved notes, with the lines that only `mine` has below them.
fn below(base: &str, saved: &str, mine: &str) -> String {
    let known: Vec<&str> = base.lines().chain(saved.lines()).collect();
    let mut text = saved.to_owned();
    for line in mine.lines().filter(|line| !known.contains(line)) {
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(line);
    }
    text
}

/// Joins two versions of the same notes. Where both changed the same part, the saved one stays
/// and the lines only this window has go below it.
fn merge(base: &str, saved: &str, mine: &str) -> String {
    if saved == base || saved == mine {
        return mine.to_owned();
    }
    if mine == base {
        return saved.to_owned();
    }
    let chars = |text: &str| text.chars().collect::<Vec<char>>();
    let (base_chars, saved_chars, mine_chars) = (chars(base), chars(saved), chars(mine));
    let theirs = change(&base_chars, &saved_chars);
    let ours = change(&base_chars, &mine_chars);
    let is_same_place = theirs.0 == ours.0 && theirs.1 == ours.1;
    let (first, second) = if is_same_place {
        return below(base, saved, mine);
    } else if theirs.1 <= ours.0 {
        (theirs, ours)
    } else if ours.1 <= theirs.0 {
        (ours, theirs)
    } else {
        return below(base, saved, mine);
    };
    [
        &base_chars[..first.0],
        first.2,
        &base_chars[first.1..second.0],
        second.2,
        &base_chars[second.1..],
    ]
    .iter()
    .flat_map(|part| part.iter())
    .collect()
}

#[cfg(test)]
mod tests {
    use std::{fs, path::PathBuf};

    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nebula-saver-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn notes(base: &str, text: &str) -> Notes {
        Notes {
            base: base.into(),
            text: text.into(),
        }
    }

    /// Saves and waits for the answer.
    fn save(saver: &Saver, dir: &Path, base: &str, text: &str) -> Saved {
        let (sender, answer) = mpsc::channel();
        saver.save_notes(dir, notes(base, text), move |saved| {
            sender.send(saved).unwrap();
        });
        answer.recv().unwrap()
    }

    #[test]
    fn it_is_busy_until_the_last_job_is_done() {
        let saver = Saver::start();
        let (sender, may_end) = mpsc::channel::<()>();
        saver.run(move || may_end.recv().unwrap());
        assert!(saver.is_busy());
        sender.send(()).unwrap();
        saver.flush();
        assert!(!saver.is_busy());
    }

    #[test]
    fn nothing_is_kept_once_it_is_closed() {
        let dir = scratch("closed");
        let saver = Saver::start();
        saver.close();
        saver.save_notes(&dir, notes("", "a"), |_| panic!("saved"));
        assert!(!saver.finish(&dir));
        assert!(!dir.exists());
    }

    #[test]
    fn two_versions_of_notes_are_joined() {
        for (base, saved, mine, joined) in [
            ("a", "a", "ab", "ab"),
            ("a", "ab", "a", "ab"),
            (
                "milk\neggs",
                "milk\neggs\ntea",
                "oat milk\neggs",
                "oat milk\neggs\ntea",
            ),
            (
                "milk\neggs",
                "oat milk\neggs",
                "milk\neggs\ntea",
                "oat milk\neggs\ntea",
            ),
            ("", "theirs", "mine", "theirs\nmine"),
            (
                "call Sam",
                "call Robin",
                "call Alex",
                "call Robin\ncall Alex",
            ),
            ("one two", "", "one three", "one three"),
            ("x", "x", "", ""),
            ("aaa", "aa", "aaaa", "aaa"),
        ] {
            assert_eq!(merge(base, saved, mine), joined, "{base} {saved} {mine}");
        }
    }

    #[test]
    fn another_windows_notes_are_never_overwritten() {
        let dir = scratch("windows");
        let (first, second) = (Saver::start(), Saver::start());
        assert_eq!(save(&first, &dir, "", "a\nb").result, Ok("a\nb".into()));
        assert_eq!(save(&first, &dir, "a\nb", "A\nb").result, Ok("A\nb".into()));
        // Typed over what was there before.
        let saved = save(&second, &dir, "a\nb", "a\nb\nc");
        assert_eq!(saved.sent, "a\nb\nc");
        assert_eq!(saved.result, Ok("A\nb\nc".into()));
        assert_eq!(saved_notes(&dir).unwrap(), "A\nb\nc");
        // The next ones of that window follow the ones it sent, not the joined ones.
        let saved = save(&second, &dir, "a\nb\nc", "a\nb\ncd");
        assert_eq!(saved.result, Ok("A\nb\ncd".into()));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn refused_notes_are_kept_and_tried_again() {
        let dir = scratch("refused");
        // A file is where the folder belongs.
        fs::write(&dir, "").unwrap();
        let saver = Saver::start();
        assert!(save(&saver, &dir, "", "a").result.is_err());
        assert!(save(&saver, &dir, "a", "ab").result.is_err());
        assert_eq!(saver.unsaved_notes().as_deref(), Some("ab"));
        assert!(saver.finish(&dir));
        fs::remove_file(&dir).unwrap();
        fs::create_dir(&dir).unwrap();
        assert!(!saver.finish(&dir));
        assert_eq!(saved_notes(&dir).unwrap(), "ab");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn joined_notes_still_have_to_fit() {
        let dir = scratch("long");
        let saver = Saver::start();
        let long = "a".repeat(MAX_NOTES_CHARS);
        assert!(save(&saver, &dir, "", &long).result.is_ok());
        assert!(save(&saver, &dir, "", "more").result.is_err());
        assert_eq!(saved_notes(&dir).unwrap(), long);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn only_one_window_ends_a_timer() {
        let dir = scratch("timer");
        fs::create_dir_all(&dir).unwrap();
        let running = r#"{"end":5000,"mode":"run","total":60000}"#;
        userdata::set(&dir, TIMER_KEY, running).unwrap();
        assert!(!finish_timer(&dir, 4000).unwrap());
        assert!(finish_timer(&dir, 5000).unwrap());
        assert!(!finish_timer(&dir, 5000).unwrap());
        assert_eq!(
            userdata::get(&dir, TIMER_KEY).as_deref(),
            Some(r#"{"mode":"done","total":60000}"#)
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn jobs_keep_their_order_and_end_with_closing() {
        let saver = Saver::start();
        let (sender, done) = mpsc::channel();
        for number in 0..20 {
            let sender = sender.clone();
            saver.run(move || sender.send(number).unwrap());
        }
        saver.flush();
        assert!(done.try_iter().eq(0..20));
        saver.close();
        saver.run(move || sender.send(20).unwrap());
        saver.flush();
        assert!(done.try_recv().is_err());
    }
}
