//! Finds newer releases, puts them in place, and goes back if one cannot start.
//!
//! The running exe becomes `Nebula.old.exe` when a new one takes its place, and that copy watches
//! the first start of the new one. If that fails, it goes back to its own name. It is only deleted
//! once the new version has shown a page.

use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Command,
    sync::{
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
        Once,
    },
    thread,
    time::{Duration, Instant},
};

use serde_json::Value;
use tao::event_loop::EventLoopProxy;

use crate::{app::AppEvent, flavor, instance, setup, userdata};

// Other parts of Nebula know these by this path.
pub use crate::{
    dialogs::show_error,
    net::{agent, download_agent, sha256_hex},
};

const RELEASE_API: &str = "https://api.github.com/repos/pq5a/nebula/releases/latest";
const RELEASE_PAGE: &str = "https://github.com/pq5a/nebula/releases";
/// Where GitHub's API says its files are.
const DOWNLOAD_HOST: &str = "https://github.com/";
const ASSET_NAME: &str = "Nebula.exe";
const USER_AGENT: &str = "Nebula";
const PROGRESS_EVERY: Duration = Duration::from_millis(100);
/// For a copy that stays open for weeks. Without this it would never hear of a new version.
const CHECK_EVERY: Duration = Duration::from_secs(24 * 60 * 60);
const MAX_NOTES_CHARS: usize = 4000;
const MAX_JSON_BYTES: u64 = 1024 * 1024;
const MAX_EXE_BYTES: u64 = 64 * 1024 * 1024;
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const NEW_NAME: &str = "Nebula.new.exe";
pub const OLD_NAME: &str = "Nebula.old.exe";

/// Tells `Nebula.old.exe` which exe to start and watch, and which version that is.
const WATCH_VARIABLE: &str = "NEBULA_WATCH";
const WATCH_VERSION_VARIABLE: &str = "NEBULA_WATCH_VERSION";
/// Names the event a watched copy signals once it works.
const READY_VARIABLE: &str = "NEBULA_READY";
/// The last version that could not start on this PC.
const FAILED_KEY: &str = "failed-update";
/// The previous version takes a moment to close, and a virus scanner may hold on to its file.
const CLEAN_UP_TRIES: u32 = 20;
const CLEAN_UP_EVERY: Duration = Duration::from_millis(500);

/// Whether this build looks for updates at all. A copy built for testing must not be replaced.
pub const IS_ENABLED: bool = flavor::CHECKS_FOR_UPDATES && !cfg!(debug_assertions);

/// What the user is told about a newer release.
#[derive(Clone, Debug)]
pub struct Offer {
    pub version: String,
    pub notes: String,
}

#[derive(Debug, PartialEq)]
pub enum Job {
    /// `view` is the one whose user asked. The checks Nebula does by itself have none.
    Check { view: Option<u64> },
    /// Downloads the release the last check found.
    Download,
    /// Puts what was downloaded in place of the running exe.
    Install,
    /// Forgets what was downloaded, as the user no longer wants it.
    Discard,
}

/// An update that is in place, and starts the next time Nebula does.
#[derive(Clone, Debug)]
pub struct Installed {
    pub exe: PathBuf,
    version: String,
    /// The version that was running is beside it, and can watch it start.
    has_backup: bool,
}

pub struct Release {
    pub version: String,
    pub url: String,
    pub sha256: String,
    /// The release notes, for the update prompt.
    pub notes: String,
    /// The size of Nebula.exe in bytes, or 0 if GitHub did not say.
    pub size: u64,
}

fn get(agent: &ureq::Agent, url: &str, accept: &str) -> Result<ureq::Response, String> {
    agent
        .get(url)
        .set("User-Agent", USER_AGENT)
        .set("Accept", accept)
        .call()
        .map_err(|e| format!("request failed ({url}): {e}"))
}

pub type Version = (u64, u64, u64);

fn numbers(text: &str) -> Option<Vec<u64>> {
    let text = text.trim();
    let text = text.strip_prefix('v').unwrap_or(text);
    text.split('.').map(|part| part.parse().ok()).collect()
}

/// A release's version, which always has three parts.
pub fn parse_version(text: &str) -> Option<Version> {
    match numbers(text)?[..] {
        [major, minor, patch] => Some((major, minor, patch)),
        _ => None,
    }
}

/// The version in a program's file, where Windows may add a fourth part.
pub fn parse_file_version(text: &str) -> Option<Version> {
    match numbers(text)?[..] {
        [major, minor, patch] | [major, minor, patch, _] => Some((major, minor, patch)),
        _ => None,
    }
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    matches!(
        (parse_version(latest), parse_version(current)),
        (Some(l), Some(c)) if l > c
    )
}

pub fn latest_release() -> Result<Option<Release>, String> {
    let agent = agent()?;
    // GitHub answers only 60 of these an hour for everyone behind one internet connection.
    // Its website has no such limit.
    either(release_from_api(&agent, CURRENT_VERSION), || {
        release_from_page(&agent, CURRENT_VERSION)
    })
}

/// The second way's answer if the first has none. If both fail, the error names both reasons.
fn either<T>(
    first: Result<T, String>,
    second: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    first.or_else(|e| second().map_err(|also| format!("{e}; then {also}")))
}

fn release_from_api(agent: &ureq::Agent, current: &str) -> Result<Option<Release>, String> {
    let reply = get(agent, RELEASE_API, "application/vnd.github+json")?;
    let release: Value = serde_json::from_reader(reply.into_reader().take(MAX_JSON_BYTES))
        .map_err(|e| format!("release lookup returned invalid JSON: {e}"))?;
    parse_release(&release, current)
}

/// Finds the newest release on GitHub's website. The release notes and size are left out.
fn release_from_page(agent: &ureq::Agent, current: &str) -> Result<Option<Release>, String> {
    // This address leads to the newest release's own page, which has the version in its address.
    let latest = get(agent, &format!("{RELEASE_PAGE}/latest"), "text/html")?;
    let tag = latest
        .get_url()
        .strip_prefix(RELEASE_PAGE)
        .and_then(|rest| rest.strip_prefix("/tag/"))
        .filter(|tag| parse_version(tag).is_some())
        .ok_or("the release page has no version")?
        .to_owned();
    if !is_newer(&tag, current) {
        return Ok(None);
    }
    let mut page = String::new();
    get(
        agent,
        &format!("{RELEASE_PAGE}/expanded_assets/{tag}"),
        "text/html",
    )?
    .into_reader()
    .take(MAX_JSON_BYTES)
    .read_to_string(&mut page)
    .map_err(|e| format!("cannot read the release page: {e}"))?;
    let sha256 = digest_on_page(&page, &tag).ok_or("no sha256 digest on the release page")?;
    Ok(Some(Release {
        url: format!("{RELEASE_PAGE}/download/{tag}/{ASSET_NAME}"),
        version: tag,
        sha256,
        notes: String::new(),
        size: 0,
    }))
}

/// The digest listed for Nebula.exe, which comes after its link and before the next file's.
fn digest_on_page(page: &str, tag: &str) -> Option<String> {
    let link = format!("/releases/download/{tag}/{ASSET_NAME}\"");
    let (_, after) = page.split_once(&link)?;
    let own = after.split("/releases/download/").next()?;
    let (_, digest) = own.split_once("sha256:")?;
    let digest = digest.get(..64)?;
    digest
        .bytes()
        .all(|b| b.is_ascii_hexdigit())
        .then(|| digest.to_ascii_lowercase())
}

fn parse_release(release: &Value, current: &str) -> Result<Option<Release>, String> {
    let tag = release["tag_name"].as_str().ok_or("release has no tag")?;
    if !is_newer(tag, current) {
        return Ok(None);
    }
    let asset = release["assets"]
        .as_array()
        .ok_or("release has no asset list")?
        .iter()
        .find(|a| a["name"].as_str() == Some(ASSET_NAME))
        .ok_or("release has no Nebula.exe asset")?;
    let url = asset["browser_download_url"]
        .as_str()
        .ok_or("asset has no download URL")?;
    if !url.starts_with(DOWNLOAD_HOST) {
        return Err(format!("asset is not on GitHub: {url}"));
    }
    let sha256 = asset["digest"]
        .as_str()
        .and_then(|d| d.strip_prefix("sha256:"))
        .ok_or("no sha256 digest published for Nebula.exe")?;
    let notes = release["body"].as_str().unwrap_or("");

    Ok(Some(Release {
        version: tag.to_owned(),
        url: url.to_owned(),
        sha256: sha256.to_owned(),
        notes: notes.chars().take(MAX_NOTES_CHARS).collect(),
        size: asset["size"].as_u64().unwrap_or(0),
    }))
}

/// Reads at most `limit` bytes. `progress` gets the percentage of `total`, at most ten
/// times a second, and nothing if the total is unknown.
fn read_with_progress(
    mut reader: impl Read,
    total: u64,
    limit: u64,
    progress: &mut dyn FnMut(u8),
) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::with_capacity(total.min(limit) as usize);
    let mut chunk = vec![0u8; 64 * 1024];
    let mut reported: Option<(Instant, u8)> = None;
    let percent = |got: usize| {
        (got as u64 * 100)
            .checked_div(total)
            .map(|p| p.min(100) as u8)
    };
    loop {
        let count = match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(count) => count,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(format!("download interrupted: {e}")),
        };
        bytes.extend_from_slice(&chunk[..count]);
        if bytes.len() as u64 > limit {
            return Err("the download is too large".into());
        }
        if let Some(now) = percent(bytes.len()) {
            if reported.is_none_or(|(at, last)| now != last && at.elapsed() >= PROGRESS_EVERY) {
                progress(now);
                reported = Some((Instant::now(), now));
            }
        }
    }
    // The last figure is never dropped, only held back until it is due.
    if let (Some(now), Some((at, last))) = (percent(bytes.len()), reported) {
        if now != last {
            thread::sleep(PROGRESS_EVERY.saturating_sub(at.elapsed()));
            progress(now);
        }
    }
    Ok(bytes)
}

/// Returns Nebula.exe once its digest is right. It stays in memory until it is installed, where
/// no other program can change it.
fn download(release: &Release, progress: &mut dyn FnMut(u8)) -> Result<Vec<u8>, String> {
    let reply = get(&download_agent()?, &release.url, "application/octet-stream")?;
    let size = match release.size {
        0 => reply
            .header("Content-Length")
            .and_then(|length| length.parse().ok())
            .unwrap_or(0),
        size => size,
    };
    let bytes = read_with_progress(reply.into_reader(), size, MAX_EXE_BYTES, progress)?;
    check_digest(&bytes, &release.sha256)?;
    Ok(bytes)
}

fn check_digest(bytes: &[u8], sha256: &str) -> Result<(), String> {
    let got = sha256_hex(bytes);
    if !got.eq_ignore_ascii_case(sha256) {
        return Err(format!(
            "Nebula.exe failed digest check (expected {sha256}, got {got})"
        ));
    }
    Ok(())
}

fn is_named(path: &Path, name: &str) -> bool {
    path.file_name()
        .is_some_and(|own| own.eq_ignore_ascii_case(name))
}

/// Writes the file and waits until it is on the disk.
fn write_to_disk(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let failed = |e| format!("cannot write the new Nebula.exe: {e}");
    let mut file = File::create(path).map_err(failed)?;
    file.write_all(bytes).map_err(failed)?;
    file.sync_all().map_err(failed)
}

/// Moves `target` to `old` and `new` to `target`. Puts `target` back if that fails.
fn swap(new: &Path, target: &Path, old: &Path) -> Result<(), String> {
    let had_target = target.exists();
    if had_target {
        // Only removed while there is still a target, so it is never the only copy.
        if old.exists() {
            fs::remove_file(old).map_err(|e| {
                format!("cannot remove Nebula.old.exe: {e}. Close Nebula and try again")
            })?;
        }
        fs::rename(target, old).map_err(|e| format!("cannot move Nebula.exe aside: {e}"))?;
    }
    if let Err(e) = fs::rename(new, target) {
        if had_target {
            if let Err(back) = fs::rename(old, target) {
                return Err(format!(
                    "cannot put the new Nebula.exe in place ({e}), and the previous one is still named Nebula.old.exe ({back})"
                ));
            }
        }
        return Err(format!("cannot put the new Nebula.exe in place: {e}"));
    }
    Ok(())
}

/// Held while the files beside Nebula.exe change, as every open copy uses the same names.
pub fn lock(data_dir: &Path) -> Result<File, String> {
    fs::create_dir_all(data_dir)
        .and_then(|()| userdata::lock(&data_dir.join("update")))
        .map_err(|e| format!("another Nebula window is busy updating: {e}"))
}

/// Replaces `target` with `bytes` without ever leaving it half written. The new copy is
/// made beside it first, and the previous one stays as Nebula.old.exe. Hold `lock` meanwhile.
pub fn replace_exe(target: &Path, bytes: &[u8]) -> Result<(), String> {
    if is_named(target, NEW_NAME) || is_named(target, OLD_NAME) {
        return Err("Rename this copy to Nebula.exe first".into());
    }
    let dir = target.parent().ok_or("Nebula.exe has no folder")?;
    let new = dir.join(NEW_NAME);
    let result = write_to_disk(&new, bytes).and_then(|()| swap(&new, target, &dir.join(OLD_NAME)));
    if result.is_err() {
        let _ = fs::remove_file(&new);
    }
    result
}

/// Brings back the previous version when the new one cannot start.
pub fn rollback(exe: &Path) -> Result<(), String> {
    let dir = exe.parent().ok_or("Nebula.exe has no folder")?;
    let old = dir.join(OLD_NAME);
    if !old.is_file() {
        return Err("there is no previous version to restore".into());
    }
    let failed = |e| format!("cannot restore the previous Nebula.exe: {e}");
    let aside = dir.join(NEW_NAME);
    let _ = fs::remove_file(&aside);
    let has_new = exe.exists();
    if has_new {
        fs::rename(exe, &aside).map_err(failed)?;
    }
    if let Err(e) = fs::rename(&old, exe) {
        if has_new {
            let _ = fs::rename(&aside, exe);
        }
        return Err(failed(e));
    }
    let _ = fs::remove_file(&aside);
    Ok(())
}

/// Puts a downloaded update in place of `target`, which is the running exe. Returns whether
/// that one was kept. If it was moved away meanwhile, any backup there is of an unknown age.
fn install_over(data_dir: &Path, target: &Path, bytes: &[u8]) -> Result<bool, String> {
    let _lock = lock(data_dir)?;
    let has_backup = target.is_file();
    // Doing it twice would leave the new version as its own backup.
    if fs::read(target).is_ok_and(|current| current == bytes) {
        return Err(
            "Another Nebula window already installed this update. Close Nebula and open it again"
                .into(),
        );
    }
    replace_exe(target, bytes)?;
    Ok(has_backup)
}

/// Starts a version that was just put in place. The previous one watches whether it works, and
/// is put back if not.
pub fn start_new(installed: &Installed) -> Result<(), String> {
    instance::let_others_come_forward();
    if !installed.has_backup {
        return setup::launch(&installed.exe);
    }
    let old = installed.exe.with_file_name(OLD_NAME);
    let mut command = setup::command_in_its_folder(&old);
    command
        .env(WATCH_VARIABLE, &installed.exe)
        .env(WATCH_VERSION_VARIABLE, &installed.version);
    match command.spawn() {
        Ok(_) => Ok(()),
        Err(e) => {
            eprintln!("the new version starts unwatched: {e}");
            setup::launch(&installed.exe)
        }
    }
}

/// How the first start of a new version went.
#[derive(Debug, PartialEq)]
enum FirstStart {
    /// Its page is there.
    Ready,
    /// It was closed before that, which says nothing about the version.
    Closed,
    Failed(String),
}

/// What a copy that closed before it was ready says about its version. Only an error counts:
/// being slow, offline or closed by the user does not.
fn judge(exit_code: Option<i32>, is_shutting_down: bool) -> FirstStart {
    /// Windows ends programs with this when the user signs out.
    const ENDED_BY_SIGN_OUT: i32 = 0x4001_0004;
    match exit_code {
        _ if is_shutting_down => FirstStart::Closed,
        Some(0 | ENDED_BY_SIGN_OUT) => FirstStart::Closed,
        Some(code) => FirstStart::Failed(format!("it closed with error {code:#x}")),
        None => FirstStart::Failed("it closed with an error".into()),
    }
}

/// Starts `command` and waits until it is ready or has closed, however long that takes.
fn watch_first_start(command: &mut Command, ready: &instance::Ready) -> FirstStart {
    command.env(READY_VARIABLE, ready.name());
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(e) => return FirstStart::Failed(e.to_string()),
    };
    if ready.comes_before_exit(&child) {
        return FirstStart::Ready;
    }
    let code = child.wait().ok().and_then(|status| status.code());
    judge(code, instance::is_windows_closing())
}

/// Puts the previous version back and returns what to tell the user. `version` is not offered
/// again by itself, or the same failure would come back at every start.
fn go_back(exe: &Path, data_dir: &Path, version: &str, reason: &str) -> Result<String, String> {
    // Going back matters more than waiting for a window that is stuck.
    let _lock = lock(data_dir);
    let result = rollback(exe);
    if let Err(e) = userdata::set(data_dir, FAILED_KEY, version) {
        eprintln!("could not note the failed update: {e}");
    }
    let version = version.trim_start_matches('v');
    match result {
        Ok(()) => Ok(format!(
            "Nebula {version} could not start on this PC, so the version before it was put back. \
             It opens when you close this message.\n\nThe reason: {reason}"
        )),
        Err(e) => Err(format!(
            "Nebula {version} could not start on this PC ({reason}), and {e}.\n\nDownload Nebula \
             again from {RELEASE_PAGE}"
        )),
    }
}

/// `go_back`, and then starts the version that was put back. It is not watched, and has no older
/// one to go back to, so this happens once at most.
fn go_back_and_start(exe: &Path, data_dir: &Path, version: &str, reason: &str) {
    match go_back(exe, data_dir, version, reason) {
        Ok(text) => {
            show_error(&text);
            if let Err(e) = setup::launch(exe) {
                show_error(&format!("Nebula {e}"));
            }
        }
        Err(text) => show_error(&text),
    }
}

/// The exe and version `me` is asked to watch. Only the backup beside that exe ever does this.
fn watched(me: &Path, exe: Option<PathBuf>, version: Option<String>) -> Option<(PathBuf, String)> {
    let (exe, version) = (exe?, version?);
    let is_backup = is_named(me, OLD_NAME) && !is_named(&exe, OLD_NAME);
    (is_backup && exe.parent() == me.parent()).then_some((exe, version))
}

/// How this copy was started, as far as updates are concerned.
pub struct Launch {
    /// It takes the place of a copy that closed, such as the version before it.
    is_restart: bool,
    is_watched: bool,
}

/// Watches the first start of a new version if that is up to this copy, and returns `None` when
/// that is over. Call first, while there is only the main thread.
pub fn begin(data_dir: &Path) -> Option<Launch> {
    let take = |name: &str| {
        let value = std::env::var_os(name);
        // Programs started from here must not take it for their own.
        std::env::remove_var(name);
        value
    };
    let exe = take(WATCH_VARIABLE).map(PathBuf::from);
    let version = take(WATCH_VERSION_VARIABLE).and_then(|text| text.into_string().ok());
    let ready = take(READY_VARIABLE).and_then(|text| text.into_string().ok());
    let launch = Launch {
        is_restart: std::env::var_os(instance::RESTART_VARIABLE).is_some(),
        is_watched: ready.is_some(),
    };
    if let Some(name) = ready {
        instance::set_ready_name(name);
    }
    let me = std::env::current_exe().unwrap_or_default();
    if let Some((exe, version)) = watched(&me, exe, version) {
        watch(&exe, data_dir, &version, instance::Ready::new());
        return None;
    }
    if can_go_back(&launch, &me) {
        // A version that does not know how to watch, such as 2.3.0, started this one. So it
        // starts itself once more, and this copy does nothing but watch.
        if let Some(ready) = instance::Ready::new() {
            watch(&me, data_dir, CURRENT_VERSION, Some(ready));
            return None;
        }
    }
    Some(launch)
}

/// Starts `exe` and puts the version before it back if it fails. Without `ready` nothing would
/// tell a version that works from one that does not, so then only a failure to start counts.
fn watch(exe: &Path, data_dir: &Path, version: &str, ready: Option<instance::Ready>) {
    let mut command = setup::command_in_its_folder(exe);
    command.env(instance::RESTART_VARIABLE, "1");
    let start = match ready {
        Some(ready) => watch_first_start(&mut command, &ready),
        None => command
            .spawn()
            .map_or_else(|e| FirstStart::Failed(e.to_string()), |_| FirstStart::Ready),
    };
    if let FirstStart::Failed(reason) = start {
        go_back_and_start(exe, data_dir, version, &reason);
    }
}

/// Call when Nebula could not open. Right after an update the previous version is put back.
pub fn on_failed_start(launch: &Launch, data_dir: &Path, error: &str) {
    match std::env::current_exe() {
        Ok(exe) if can_go_back(launch, &exe) => {
            go_back_and_start(&exe, data_dir, CURRENT_VERSION, error);
        }
        // If this copy is watched, the one that watches sees it close and does the rest.
        _ => show_error(error),
    }
}

/// Whether nobody watches this new version, and the one before it is still there. It is, until the
/// new one has shown its page once.
fn can_go_back(launch: &Launch, exe: &Path) -> bool {
    launch.is_restart
        && !launch.is_watched
        && !is_named(exe, OLD_NAME)
        && !is_named(exe, NEW_NAME)
        && exe.with_file_name(OLD_NAME).is_file()
}

/// Call when a page is ready, which shows that this version works. Only then are the previous
/// one and anything else an update left deleted.
pub fn on_page_ready(data_dir: &Path) {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        instance::say_ready();
        let data_dir = data_dir.to_path_buf();
        thread::spawn(move || {
            remove_old_downloads(&data_dir);
            if let Ok(exe) = std::env::current_exe() {
                keep_trying(&mut || remove_leftover_beside(&exe, &data_dir));
            }
            setup::remove_moved(&data_dir, keep_trying);
        });
    });
}

/// Files that were just in use can take a while to become free.
fn keep_trying(is_done: &mut dyn FnMut() -> bool) -> bool {
    for _ in 0..CLEAN_UP_TRIES {
        if is_done() {
            return true;
        }
        thread::sleep(CLEAN_UP_EVERY);
    }
    false
}

/// Up to 2.3.0, downloads were kept in this folder.
fn remove_old_downloads(data_dir: &Path) {
    let dir = data_dir.join("update");
    for name in ["Nebula.exe", "Nebula.exe.sha256", "Nebula.exe.part"] {
        let _ = fs::remove_file(dir.join(name));
    }
    // Only works if nothing else is in it.
    let _ = fs::remove_dir(dir);
}

/// Deletes what an update left next to the running copy, which is known to work, and returns
/// whether all of it is gone. A copy running under one of the leftover names deletes nothing.
fn remove_leftover_beside(running: &Path, data_dir: &Path) -> bool {
    if is_named(running, NEW_NAME) || is_named(running, OLD_NAME) || !running.is_file() {
        return true;
    }
    let leftovers = [OLD_NAME, NEW_NAME].map(|name| running.with_file_name(name));
    if leftovers.iter().all(|file| !file.exists()) {
        return true;
    }
    // Another window may be putting the next update in place.
    let Ok(_lock) = lock(data_dir) else {
        return false;
    };
    for file in &leftovers {
        let _ = fs::remove_file(file);
    }
    leftovers.iter().all(|file| !file.exists())
}

/// Starts the thread that does every check, download and installation, one at a time and in the
/// order they were asked for. With `checks_itself` it also checks now and once a day, which only
/// one window has to do.
pub fn start(
    data_dir: PathBuf,
    proxy: EventLoopProxy<AppEvent>,
    checks_itself: bool,
) -> Sender<Job> {
    let (jobs, queue) = mpsc::channel();
    if IS_ENABLED {
        thread::spawn(move || run(queue, &data_dir, &proxy, checks_itself));
    }
    jobs
}

/// The next job, or a check of Nebula's own when `due` has come. `None` once Nebula closes.
fn next_job(queue: &Receiver<Job>, due: &mut Option<Instant>) -> Option<Job> {
    let Some(at) = *due else {
        return queue.recv().ok();
    };
    match queue.recv_timeout(at.saturating_duration_since(Instant::now())) {
        Ok(job) => Some(job),
        Err(RecvTimeoutError::Timeout) => {
            *due = Some(Instant::now() + CHECK_EVERY);
            Some(Job::Check { view: None })
        }
        Err(RecvTimeoutError::Disconnected) => None,
    }
}

/// Whether Nebula offers `version` without being asked: not twice while it is open, and not one
/// that already failed to start here. "Check for updates" still offers both.
fn is_worth_offering(version: &str, told: Option<&str>, failed: Option<&str>) -> bool {
    let is = |other: Option<&str>| {
        other.is_some_and(|other| {
            other == version
                || (parse_version(other).is_some()
                    && parse_version(other) == parse_version(version))
        })
    };
    !is(told) && !is(failed)
}

fn run(
    queue: Receiver<Job>,
    data_dir: &Path,
    proxy: &EventLoopProxy<AppEvent>,
    checks_itself: bool,
) {
    let mut due = checks_itself.then(Instant::now);
    let mut found: Option<Release> = None;
    // The release's version, and its exe.
    let mut downloaded: Option<(String, Vec<u8>)> = None;
    let mut told: Option<String> = None;
    while let Some(job) = next_job(&queue, &mut due) {
        let event = match job {
            Job::Check { view } => {
                let result = latest_release().map(|release| {
                    found = release;
                    found.as_ref().map(|release| Offer {
                        version: release.version.clone(),
                        notes: release.notes.clone(),
                    })
                });
                if let Ok(Some(offer)) = &result {
                    let failed = userdata::get(data_dir, FAILED_KEY);
                    let is_wanted =
                        is_worth_offering(&offer.version, told.as_deref(), failed.as_deref());
                    if view.is_none() && !is_wanted {
                        continue;
                    }
                    told = Some(offer.version.clone());
                }
                AppEvent::UpdateChecked { view, result }
            }
            Job::Download => match &found {
                Some(release) => {
                    let mut report = |percent| {
                        let _ = proxy.send_event(AppEvent::UpdateProgress(percent));
                    };
                    match download(release, &mut report) {
                        Ok(bytes) => {
                            downloaded = Some((release.version.clone(), bytes));
                            AppEvent::UpdateDownloaded
                        }
                        Err(e) => AppEvent::UpdateFailed(e),
                    }
                }
                None => AppEvent::UpdateFailed("the new version is no longer offered".into()),
            },
            Job::Install => {
                let result = downloaded
                    .take()
                    .ok_or_else(|| "the downloaded update is missing".to_string())
                    .and_then(|(version, bytes)| {
                        let exe = setup::current_exe()?;
                        let has_backup = install_over(data_dir, &exe, &bytes)?;
                        Ok(Installed {
                            exe,
                            version,
                            has_backup,
                        })
                    });
                match result {
                    Ok(installed) => AppEvent::UpdateInstalled(installed),
                    Err(e) => AppEvent::UpdateFailed(e),
                }
            }
            Job::Discard => {
                downloaded = None;
                continue;
            }
        };
        if proxy.send_event(event).is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of one test's own, removed afterwards.
    struct Folder(PathBuf);

    impl std::ops::Deref for Folder {
        type Target = Path;
        fn deref(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// A fresh folder holding the given files.
    fn folder(test: &str, files: &[(&str, &str)]) -> Folder {
        let dir = std::env::temp_dir().join(format!("nebula-upd-{}-{test}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        for (name, text) in files {
            fs::write(dir.join(name), text).unwrap();
        }
        Folder(dir)
    }

    fn text(dir: &Path, name: &str) -> Option<String> {
        fs::read_to_string(dir.join(name)).ok()
    }

    #[test]
    fn an_update_replaces_the_exe_and_keeps_the_old_one() {
        let dir = folder("install", &[("Nebula.exe", "one"), (OLD_NAME, "zero")]);
        let exe = dir.join("Nebula.exe");
        assert_eq!(install_over(&dir, &exe, b"two"), Ok(true));
        assert_eq!(text(&dir, "Nebula.exe").as_deref(), Some("two"));
        assert_eq!(text(&dir, OLD_NAME).as_deref(), Some("one"));
        assert_eq!(text(&dir, NEW_NAME), None);

        // Another window doing the same must not lose the previous version.
        assert!(install_over(&dir, &exe, b"two").is_err());
        assert_eq!(text(&dir, OLD_NAME).as_deref(), Some("one"));

        // A backup that was there before is not the version that runs.
        fs::remove_file(&exe).unwrap();
        assert_eq!(install_over(&dir, &exe, b"three"), Ok(false));
    }

    #[test]
    fn a_damaged_download_is_refused() {
        assert!(check_digest(b"two", &sha256_hex(b"two")).is_ok());
        assert!(check_digest(b"two", &sha256_hex(b"two").to_uppercase()).is_ok());
        assert!(check_digest(b"tw", &sha256_hex(b"two")).is_err());
        assert!(check_digest(b"two", "").is_err());
    }

    #[test]
    fn a_download_must_be_on_github_over_https() {
        for url in [
            "http://github.com/pq5a/nebula/releases/download/v9.0.0/Nebula.exe",
            "https://github.com.example.org/Nebula.exe",
            "Nebula.exe",
        ] {
            let release = serde_json::json!({
                "tag_name": "v9.0.0",
                "assets": [{ "name": "Nebula.exe", "browser_download_url": url,
                             "digest": "sha256:ab" }],
            });
            assert!(parse_release(&release, "0.1.0").is_err(), "{url}");
        }
    }

    #[test]
    fn the_website_is_asked_if_the_api_fails_and_both_errors_are_kept() {
        let bad = || Err::<u8, _>("api".to_string());
        assert_eq!(either(Ok(1), || panic!("not needed")), Ok(1));
        assert_eq!(either(bad(), || Ok(2)), Ok(2));
        let error = either(bad(), || Err("page".into())).unwrap_err();
        assert!(error.contains("api") && error.contains("page"), "{error}");
    }

    #[cfg(windows)]
    fn cmd(line: &str) -> Command {
        let mut command = Command::new(setup::system_exe("cmd.exe"));
        command.args(["/d", "/c", line]);
        command
    }

    #[cfg(windows)]
    #[test]
    fn a_first_start_is_judged_by_its_signal_and_how_it_closes() {
        let ready = || instance::Ready::new().unwrap();
        assert_eq!(
            watch_first_start(&mut cmd("exit 0"), &ready()),
            FirstStart::Closed
        );
        for line in ["exit 1", "exit -1073741819"] {
            let start = watch_first_start(&mut cmd(line), &ready());
            assert!(matches!(start, FirstStart::Failed(_)), "{line}: {start:?}");
        }
        let missing = &mut Command::new(std::env::temp_dir().join("nebula-gone.exe"));
        assert!(matches!(
            watch_first_start(missing, &ready()),
            FirstStart::Failed(_)
        ));

        // It is given the name of its event, and is not waited for once it has signalled.
        let ready = ready();
        let name = ready.name().to_owned();
        let signal = thread::spawn(move || {
            thread::sleep(Duration::from_millis(300));
            instance::signal(&name);
        });
        let started = Instant::now();
        let line = format!(
            "(if not %{READY_VARIABLE}%=={} exit 1) & ping -n 9 127.0.0.1 >nul",
            ready.name()
        );
        assert_eq!(
            watch_first_start(&mut cmd(&line), &ready),
            FirstStart::Ready
        );
        assert!(started.elapsed() < Duration::from_secs(6));
        signal.join().unwrap();
    }

    #[test]
    fn signing_out_of_windows_says_nothing_about_a_version() {
        assert_eq!(judge(Some(1), true), FirstStart::Closed);
        assert_eq!(judge(Some(0x4001_0004), false), FirstStart::Closed);
        assert_eq!(
            judge(Some(-1_073_741_819), false),
            FirstStart::Failed("it closed with error 0xc0000005".into())
        );
    }

    #[test]
    fn going_back_restores_the_old_version_and_happens_once() {
        let dir = folder("back", &[("Nebula.exe", "bad"), (OLD_NAME, "one")]);
        let exe = dir.join("Nebula.exe");
        let after_update = Launch {
            is_restart: true,
            is_watched: false,
        };
        assert!(can_go_back(&after_update, &exe));
        let message = go_back(&exe, &dir, "v9.0.0", "it broke").unwrap();
        assert!(message.contains("Nebula 9.0.0 could not start") && message.contains("it broke"));
        assert_eq!(text(&dir, "Nebula.exe").as_deref(), Some("one"));
        assert!(!dir.join(OLD_NAME).exists() && !dir.join(NEW_NAME).exists());

        // The version that was put back has nothing to go back to, even if it fails as well.
        assert!(!can_go_back(&after_update, &exe));
        assert!(go_back(&exe, &dir, "v9.0.0", "x").is_err());
        assert_eq!(text(&dir, "Nebula.exe").as_deref(), Some("one"));

        // Nor is the one that failed offered by itself.
        let failed = userdata::get(&dir, FAILED_KEY);
        assert!(!is_worth_offering("v9.0.0", None, failed.as_deref()));
        assert!(is_worth_offering("v9.0.1", None, failed.as_deref()));
    }

    #[test]
    fn only_an_unwatched_restart_with_a_backup_can_go_back() {
        let dir = folder("normal", &[("Nebula.exe", "two"), (OLD_NAME, "one")]);
        let launch = |is_restart| Launch {
            is_restart,
            is_watched: false,
        };
        let exe = dir.join("Nebula.exe");
        assert!(!can_go_back(&launch(false), &exe));
        assert!(can_go_back(&launch(true), &exe));
        // A watched copy must not watch itself in turn.
        let is_watched = Launch {
            is_restart: true,
            is_watched: true,
        };
        assert!(!can_go_back(&is_watched, &exe));
        assert!(!can_go_back(&launch(true), &dir.join(OLD_NAME)));
        assert!(!can_go_back(&launch(true), &dir.join(NEW_NAME)));
    }

    #[test]
    fn only_the_backup_beside_an_exe_watches_it() {
        let (dir, version) = (Path::new(r"C:\app"), || Some("v9".to_string()));
        let (old, exe) = (dir.join(OLD_NAME), dir.join("Nebula.exe"));
        assert!(watched(&old, Some(exe.clone()), version()).is_some());
        assert!(watched(&old, Some(exe.clone()), None).is_none());
        assert!(watched(&old, None, version()).is_none());
        assert!(watched(&old, Some(old.clone()), version()).is_none());
        assert!(watched(&exe, Some(exe.clone()), version()).is_none());
        assert!(watched(&old, Some(r"C:\other\Nebula.exe".into()), version()).is_none());
    }

    #[test]
    fn nothing_is_offered_twice_by_itself() {
        assert!(is_worth_offering("v2.0.0", None, None));
        assert!(!is_worth_offering("v2.0.0", Some("v2.0.0"), None));
        assert!(!is_worth_offering("v2.0.0", None, Some("2.0.0")));
        assert!(is_worth_offering("v2.0.1", Some("v2.0.0"), Some("x")));
    }

    #[test]
    fn a_check_is_due_at_once_and_then_daily() {
        let (jobs, queue) = mpsc::channel();
        let mut due = Some(Instant::now());
        assert_eq!(next_job(&queue, &mut due), Some(Job::Check { view: None }));
        assert!(due.unwrap() > Instant::now() + CHECK_EVERY / 2);
        jobs.send(Job::Download).unwrap();
        assert_eq!(next_job(&queue, &mut due), Some(Job::Download));
        drop(jobs);
        assert_eq!(next_job(&queue, &mut due), None);
        assert_eq!(next_job(&queue, &mut None), None);
    }

    #[test]
    fn only_old_downloads_are_cleared() {
        let dir = folder("downloads", &[]);
        let update = dir.join("update");
        fs::create_dir_all(&update).unwrap();
        for name in ["Nebula.exe", "Nebula.exe.sha256", "mine.txt"] {
            fs::write(update.join(name), "x").unwrap();
        }
        remove_old_downloads(&dir);
        assert!(!update.join("Nebula.exe").exists() && update.join("mine.txt").is_file());
        fs::remove_file(update.join("mine.txt")).unwrap();
        remove_old_downloads(&dir);
        assert!(!update.exists());
    }

    #[test]
    fn a_failed_swap_puts_the_exe_back() {
        let dir = folder("swap", &[("Nebula.exe", "one")]);
        let target = dir.join("Nebula.exe");
        assert!(swap(&dir.join("missing"), &target, &dir.join(OLD_NAME)).is_err());
        assert_eq!(text(&dir, "Nebula.exe").as_deref(), Some("one"));
    }

    #[test]
    fn a_lone_old_copy_survives_a_replacement() {
        let dir = folder("lone", &[(OLD_NAME, "zero")]);
        replace_exe(&dir.join("Nebula.exe"), b"two").unwrap();
        assert_eq!(text(&dir, OLD_NAME).as_deref(), Some("zero"));
        assert_eq!(text(&dir, "Nebula.exe").as_deref(), Some("two"));
        assert!(replace_exe(&dir.join(OLD_NAME), b"two").is_err());
    }

    #[test]
    fn rollback_restores_the_previous_version() {
        let dir = folder("rollback", &[("Nebula.exe", "broken"), (OLD_NAME, "one")]);
        let exe = dir.join("Nebula.exe");
        rollback(&exe).unwrap();
        assert_eq!(text(&dir, "Nebula.exe").as_deref(), Some("one"));
        assert_eq!(text(&dir, OLD_NAME), None);
        assert_eq!(text(&dir, NEW_NAME), None);
        assert!(rollback(&exe).is_err());
        assert_eq!(text(&dir, "Nebula.exe").as_deref(), Some("one"));
    }

    #[test]
    fn leftovers_go_only_while_another_copy_runs() {
        let files = [("Nebula.exe", "a"), (OLD_NAME, "b"), (NEW_NAME, "c")];
        let dir = folder("leftover", &files);
        assert!(remove_leftover_beside(&dir.join(OLD_NAME), &dir));
        assert!(remove_leftover_beside(&dir.join(NEW_NAME), &dir));
        assert!(remove_leftover_beside(&dir.join("gone.exe"), &dir));
        assert!(files.iter().all(|(name, _)| dir.join(name).is_file()));
        assert!(remove_leftover_beside(&dir.join("Nebula.exe"), &dir));
        assert!(dir.join("Nebula.exe").is_file());
        assert!(!dir.join(OLD_NAME).exists() && !dir.join(NEW_NAME).exists());
    }

    #[test]
    fn progress_is_limited_and_ends_at_the_total() {
        /// Hands out one byte at a time.
        struct Slow(u32);
        impl Read for Slow {
            fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
                if self.0 == 0 {
                    return Ok(0);
                }
                self.0 -= 1;
                buffer[0] = 1;
                Ok(1)
            }
        }
        let mut seen = Vec::new();
        let started = Instant::now();
        let bytes = read_with_progress(Slow(200), 200, 200, &mut |p| seen.push(p)).unwrap();
        assert_eq!(bytes.len(), 200);
        assert_eq!(seen.last(), Some(&100));
        assert!(seen.len() as u128 <= started.elapsed().as_millis() / 100 + 1);
        assert!(read_with_progress(Slow(9), 0, 8, &mut |_| panic!()).is_err());
    }

    #[test]
    fn release_notes_are_capped_and_the_size_is_read() {
        let release = serde_json::json!({
            "tag_name": "v9.0.0",
            "body": "é".repeat(5000),
            "assets": [{ "name": "Nebula.exe", "browser_download_url": "https://github.com/u",
                         "digest": "sha256:ab", "size": 7 }],
        });
        let found = parse_release(&release, "0.1.0").unwrap().unwrap();
        assert_eq!(found.notes.chars().count(), 4000);
        assert_eq!(found.size, 7);
        assert!(parse_release(&release, "9.0.0").unwrap().is_none());
    }

    #[test]
    fn the_page_digest_is_the_one_for_nebula() {
        let (other, own) = ("a".repeat(64), "b".repeat(64));
        let file = |name: &str, digest: &str| {
            format!("<a href=\"/pq5a/nebula/releases/download/v9.0.0/{name}\">x</a> {digest}")
        };
        let page = file("Other.exe", &format!("sha256:{other}"))
            + &file("Nebula.exe", &format!("sha256:{own}"));
        assert_eq!(digest_on_page(&page, "v9.0.0"), Some(own));
        assert_eq!(digest_on_page(&page, "v8.0.0"), None);
        // Another file's digest is never taken for Nebula's.
        let page = file("Nebula.exe", "") + &file("Other.exe", &format!("sha256:{other}"));
        assert_eq!(digest_on_page(&page, "v9.0.0"), None);
        for bad in [
            "sha256:abc".to_owned(),
            format!("sha256:{}", "z".repeat(64)),
        ] {
            assert_eq!(digest_on_page(&file("Nebula.exe", &bad), "v9.0.0"), None);
        }
    }

    #[test]
    #[ignore = "uses the network"]
    fn the_website_offers_a_release_that_downloads() {
        let agent = agent().unwrap();
        let release = release_from_page(&agent, "0.0.1").unwrap().unwrap();
        assert!(release_from_page(&agent, &release.version)
            .unwrap()
            .is_none());
        let mut last = 0;
        download(&release, &mut |percent| last = percent).unwrap();
        assert_eq!(last, 100);
        // Whatever the API says, the check finds its answer.
        latest_release().unwrap();
        println!("found {}", release.version);
    }

    #[test]
    fn versions_parse_with_or_without_v() {
        assert_eq!(parse_version("v0.2.0"), Some((0, 2, 0)));
        assert_eq!(parse_version("1.10.3"), Some((1, 10, 3)));
        assert_eq!(parse_version("0.2"), None);
        assert_eq!(parse_version("0.2.0-beta"), None);
        assert_eq!(parse_version(""), None);
        assert_eq!(parse_version("0.2.0.0"), None);
    }

    #[test]
    fn the_version_in_a_file_may_have_a_fourth_part() {
        assert_eq!(parse_file_version("0.9.0"), Some((0, 9, 0)));
        assert_eq!(parse_file_version("0.9.0.7"), Some((0, 9, 0)));
        assert!(parse_file_version("0.10.0") > parse_file_version("0.9.0"));
        for bad in ["", "0.9", "1.2.3.4.5", "1.2.3.x"] {
            assert_eq!(parse_file_version(bad), None, "{bad}");
        }
    }

    #[test]
    fn only_strictly_newer_releases_count() {
        assert!(is_newer("v0.2.0", "0.1.0"));
        assert!(is_newer("v0.10.0", "0.9.9"));
        assert!(!is_newer("v0.2.0", "0.2.0"));
        assert!(!is_newer("v0.1.0", "0.2.0"));
        assert!(!is_newer("nightly", "0.2.0"));
    }

    /// Opens a file so that nothing else can read, move or delete it.
    #[cfg(windows)]
    fn hold(path: &Path) -> File {
        use std::os::windows::fs::OpenOptionsExt;
        fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(path)
            .unwrap()
    }

    #[cfg(windows)]
    #[test]
    fn a_locked_file_stops_a_replacement_and_nothing_is_lost() {
        for (test, locked, message) in [
            ("locked-exe", "Nebula.exe", "move Nebula.exe aside"),
            ("locked-old", OLD_NAME, "remove Nebula.old.exe"),
        ] {
            let dir = folder(test, &[("Nebula.exe", "one"), (OLD_NAME, "zero")]);
            let held = hold(&dir.join(locked));
            let error = install_over(&dir, &dir.join("Nebula.exe"), b"two").unwrap_err();
            drop(held);
            assert!(error.contains(message), "{error}");
            assert_eq!(text(&dir, "Nebula.exe").as_deref(), Some("one"));
            assert_eq!(text(&dir, NEW_NAME), None);
            install_over(&dir, &dir.join("Nebula.exe"), b"two").unwrap();
            assert_eq!(text(&dir, "Nebula.exe").as_deref(), Some("two"));
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_failed_rollback_keeps_the_exe_in_place() {
        for (test, locked) in [("back-old", OLD_NAME), ("back-exe", "Nebula.exe")] {
            let dir = folder(test, &[("Nebula.exe", "new"), (OLD_NAME, "one")]);
            let held = hold(&dir.join(locked));
            assert!(rollback(&dir.join("Nebula.exe")).is_err(), "{locked}");
            drop(held);
            assert_eq!(text(&dir, "Nebula.exe").as_deref(), Some("new"));
            assert_eq!(text(&dir, OLD_NAME).as_deref(), Some("one"));
            assert_eq!(text(&dir, NEW_NAME), None);
        }
    }

    #[test]
    fn rollback_works_without_an_exe_and_needs_a_real_old_one() {
        let dir = folder("back-missing", &[(OLD_NAME, "one")]);
        let exe = dir.join("Nebula.exe");
        rollback(&exe).unwrap();
        assert_eq!(text(&dir, "Nebula.exe").as_deref(), Some("one"));
        fs::create_dir(dir.join(OLD_NAME)).unwrap();
        assert!(rollback(&exe).is_err());
        assert_eq!(text(&dir, "Nebula.exe").as_deref(), Some("one"));
    }

    #[test]
    fn a_copy_under_a_leftover_name_is_never_replaced() {
        let dir = folder("names", &[("nebula.NEW.exe", "one")]);
        for name in ["nebula.NEW.exe", "NEBULA.OLD.EXE"] {
            assert!(replace_exe(&dir.join(name), b"two").is_err());
        }
        assert_eq!(text(&dir, "nebula.NEW.exe").as_deref(), Some("one"));
    }

    #[test]
    fn a_broken_connection_fails_and_an_interrupted_read_is_retried() {
        /// Answers with each kind of result in turn, then ends.
        struct Script(Vec<Result<u8, std::io::ErrorKind>>);
        impl Read for Script {
            fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
                if self.0.is_empty() {
                    return Ok(0);
                }
                buffer[0] = self.0.remove(0)?;
                Ok(1)
            }
        }
        use std::io::ErrorKind::{ConnectionReset, Interrupted};
        let read = |script| read_with_progress(Script(script), 0, 2, &mut |_| {});
        assert_eq!(read(vec![Ok(1), Err(Interrupted), Ok(2)]), Ok(vec![1, 2]));
        assert!(read(vec![Ok(1), Err(ConnectionReset)])
            .unwrap_err()
            .contains("interrupted"));
        // More than the release said it would be.
        let mut seen = Vec::new();
        read_with_progress(&b"four"[..], 2, 9, &mut |p| seen.push(p)).unwrap();
        assert_eq!(seen, [100]);
    }

    #[test]
    fn release_notes_are_cut_between_characters() {
        let release = |body: Value| {
            serde_json::json!({
                "tag_name": "v9.0.0",
                "body": body,
                "assets": [{ "name": "Nebula.exe", "browser_download_url": "https://github.com/u",
                             "digest": "sha256:ab" }],
            })
        };
        let notes = |body: Value| {
            parse_release(&release(body), "0.1.0")
                .unwrap()
                .unwrap()
                .notes
        };
        let long = format!("a{}", "\u{1f319}".repeat(MAX_NOTES_CHARS));
        let cut = notes(Value::from(long.as_str()));
        assert_eq!(cut.chars().count(), MAX_NOTES_CHARS);
        assert!(long.starts_with(&cut) && cut.ends_with('\u{1f319}'));
        assert_eq!(notes(Value::Null), "");
    }

    #[test]
    fn an_incomplete_release_is_an_error_only_if_it_is_newer() {
        for assets in [
            serde_json::json!(null),
            serde_json::json!([]),
            serde_json::json!([{ "name": "nebula.zip" }]),
            serde_json::json!([{ "name": "Nebula.exe", "digest": "sha256:ab" }]),
            serde_json::json!([{ "name": "Nebula.exe", "browser_download_url": "https://github.com/u" }]),
            serde_json::json!([{ "name": "Nebula.exe", "browser_download_url": "https://github.com/u",
                                 "digest": "md5:ab" }]),
        ] {
            let release = serde_json::json!({ "tag_name": "v9.0.0", "assets": assets });
            assert!(parse_release(&release, "0.1.0").is_err(), "{assets}");
            assert!(parse_release(&release, "9.0.0").unwrap().is_none());
        }
        assert!(parse_release(&serde_json::json!({}), "0.1.0").is_err());
    }
}
