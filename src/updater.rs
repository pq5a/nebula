use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        mpsc::{self, Receiver, Sender},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};

use serde_json::Value;
use sha2::{Digest, Sha256};
use tao::event_loop::EventLoopProxy;

use crate::{app::AppEvent, flavor};

const RELEASE_API: &str = "https://api.github.com/repos/pq5a/nebula/releases/latest";
const RELEASE_PAGE: &str = "https://github.com/pq5a/nebula/releases";
const ASSET_NAME: &str = "Nebula.exe";
const USER_AGENT: &str = "Nebula";
const TIMEOUT: Duration = Duration::from_secs(60);
/// Downloads have no limit on the whole request, only on connecting and on each silence.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
const STALL_TIMEOUT: Duration = Duration::from_secs(60);
const PROGRESS_EVERY: Duration = Duration::from_millis(100);
const MAX_NOTES_CHARS: usize = 4000;
const MAX_JSON_BYTES: u64 = 1024 * 1024;
const MAX_EXE_BYTES: u64 = 64 * 1024 * 1024;
const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const STAGED_NAME: &str = "Nebula.exe";
const DIGEST_NAME: &str = "Nebula.exe.sha256";
pub const NEW_NAME: &str = "Nebula.new.exe";
pub const OLD_NAME: &str = "Nebula.old.exe";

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
    /// `view` is the one whose user asked. The check at launch has none.
    Check { view: Option<u64> },
    /// Downloads the release the last check found.
    Download,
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

fn builder() -> Result<ureq::AgentBuilder, String> {
    let tls = native_tls::TlsConnector::new().map_err(|e| format!("TLS unavailable: {e}"))?;
    Ok(ureq::AgentBuilder::new().tls_connector(Arc::new(tls)))
}

/// For small requests, which get a minute in all.
pub fn agent() -> Result<ureq::Agent, String> {
    Ok(builder()?.timeout(TIMEOUT).build())
}

/// For large files, which a slow connection may take many minutes over.
pub fn download_agent() -> Result<ureq::Agent, String> {
    Ok(builder()?
        .timeout_connect(CONNECT_TIMEOUT)
        .timeout_read(STALL_TIMEOUT)
        .timeout_write(STALL_TIMEOUT)
        .build())
}

fn get(agent: &ureq::Agent, url: &str, accept: &str) -> Result<ureq::Response, String> {
    agent
        .get(url)
        .set("User-Agent", USER_AGENT)
        .set("Accept", accept)
        .call()
        .map_err(|e| format!("request failed ({url}): {e}"))
}

fn parse_version(text: &str) -> Option<(u64, u64, u64)> {
    let text = text.trim();
    let text = text.strip_prefix('v').unwrap_or(text);
    let parts: Vec<u64> = text
        .split('.')
        .map(|p| p.parse().ok())
        .collect::<Option<_>>()?;
    match parts[..] {
        [major, minor, patch] => Some((major, minor, patch)),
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
    let reply = match get(&agent, RELEASE_API, "application/vnd.github+json") {
        Ok(reply) => reply,
        // GitHub answers only 60 of these an hour for everyone behind one internet connection.
        // Its website has no such limit.
        Err(e) => return release_from_page(&agent, CURRENT_VERSION).map_err(|_| e),
    };
    let release: Value = serde_json::from_reader(reply.into_reader().take(MAX_JSON_BYTES))
        .map_err(|e| format!("release lookup returned invalid JSON: {e}"))?;
    parse_release(&release, CURRENT_VERSION)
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
    let mut bytes = Vec::new();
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

fn download(
    release: &Release,
    data_dir: &Path,
    progress: &mut dyn FnMut(u8),
) -> Result<PathBuf, String> {
    let reply = get(&download_agent()?, &release.url, "application/octet-stream")?;
    let size = match release.size {
        0 => reply
            .header("Content-Length")
            .and_then(|length| length.parse().ok())
            .unwrap_or(0),
        size => size,
    };
    let bytes = read_with_progress(reply.into_reader(), size, MAX_EXE_BYTES, progress)?;
    stage(data_dir, &bytes, &release.sha256)
}

/// Keeps a checked download, with its digest so that installing can check it again.
fn stage(data_dir: &Path, bytes: &[u8], sha256: &str) -> Result<PathBuf, String> {
    let got = sha256_hex(bytes);
    if got != sha256 {
        return Err(format!(
            "Nebula.exe failed digest check (expected {sha256}, got {got})"
        ));
    }
    let dir = data_dir.join("update");
    fs::create_dir_all(&dir).map_err(|e| format!("cannot create update folder: {e}"))?;
    let part = dir.join("Nebula.exe.part");
    let staged = dir.join(STAGED_NAME);
    fs::write(&part, bytes).map_err(|e| format!("cannot write update: {e}"))?;
    fs::write(dir.join(DIGEST_NAME), sha256).map_err(|e| format!("cannot write update: {e}"))?;
    fs::rename(&part, &staged).map_err(|e| format!("cannot stage update: {e}"))?;
    Ok(staged)
}

fn is_named(path: &Path, name: &str) -> bool {
    path.file_name()
        .is_some_and(|own| own.eq_ignore_ascii_case(name))
}

/// Writes the file, flushes it to disk and reads it back.
fn write_checked(path: &Path, bytes: &[u8], sha256: &str) -> Result<(), String> {
    let failed = |e| format!("cannot write the new Nebula.exe: {e}");
    let mut file = File::create(path).map_err(failed)?;
    file.write_all(bytes).map_err(failed)?;
    file.sync_all().map_err(failed)?;
    drop(file);
    let written = fs::read(path).map_err(failed)?;
    if sha256_hex(&written) != sha256 {
        return Err("the new Nebula.exe failed its digest check".into());
    }
    Ok(())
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

/// Replaces `target` with `bytes` without ever leaving it half written. The new copy is
/// made beside it first, and the previous one stays as Nebula.old.exe.
pub fn replace_exe(target: &Path, bytes: &[u8], sha256: &str) -> Result<(), String> {
    if is_named(target, NEW_NAME) || is_named(target, OLD_NAME) {
        return Err("Rename this copy to Nebula.exe first".into());
    }
    let dir = target.parent().ok_or("Nebula.exe has no folder")?;
    let new = dir.join(NEW_NAME);
    let result =
        write_checked(&new, bytes, sha256).and_then(|()| swap(&new, target, &dir.join(OLD_NAME)));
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

pub fn install(data_dir: &Path) -> Result<PathBuf, String> {
    let current = std::env::current_exe().map_err(|e| format!("cannot find Nebula.exe: {e}"))?;
    install_over(data_dir, &current)?;
    Ok(current)
}

fn install_over(data_dir: &Path, target: &Path) -> Result<(), String> {
    let dir = data_dir.join("update");
    let staged = dir.join(STAGED_NAME);
    let missing = |_| "the downloaded update is missing".to_string();
    let bytes = fs::read(&staged).map_err(missing)?;
    let sha256 = fs::read_to_string(dir.join(DIGEST_NAME)).map_err(missing)?;
    if sha256_hex(&bytes) != sha256 {
        return Err("the downloaded update is damaged".into());
    }
    replace_exe(target, &bytes, &sha256)?;
    let _ = fs::remove_file(&staged);
    let _ = fs::remove_file(dir.join(DIGEST_NAME));
    Ok(())
}

pub fn remove_leftover() {
    if let Ok(exe) = std::env::current_exe() {
        remove_leftover_beside(&exe);
    }
}

/// Deletes what an update left next to the running copy, which is known to work. A copy
/// running under one of the leftover names deletes nothing.
fn remove_leftover_beside(running: &Path) {
    if is_named(running, NEW_NAME) || is_named(running, OLD_NAME) || !running.is_file() {
        return;
    }
    if let Some(dir) = running.parent() {
        let _ = fs::remove_file(dir.join(OLD_NAME));
        let _ = fs::remove_file(dir.join(NEW_NAME));
    }
}

/// Starts the thread that does every check and download, one at a time and in the order they
/// were asked for. `checks_now` makes its first job a check, which only one window has to do.
pub fn start(data_dir: PathBuf, proxy: EventLoopProxy<AppEvent>, checks_now: bool) -> Sender<Job> {
    let (jobs, queue) = mpsc::channel();
    if IS_ENABLED {
        if checks_now {
            let _ = jobs.send(Job::Check { view: None });
        }
        thread::spawn(move || run(queue, &data_dir, &proxy));
    }
    jobs
}

fn run(queue: Receiver<Job>, data_dir: &Path, proxy: &EventLoopProxy<AppEvent>) {
    let mut found: Option<Release> = None;
    for job in queue {
        let event = match (job, &found) {
            (Job::Check { view }, _) => {
                let result = latest_release().map(|release| {
                    found = release;
                    found.as_ref().map(|release| Offer {
                        version: release.version.clone(),
                        notes: release.notes.clone(),
                    })
                });
                AppEvent::UpdateChecked { view, result }
            }
            (Job::Download, Some(release)) => {
                let mut report = |percent| {
                    let _ = proxy.send_event(AppEvent::UpdateProgress(percent));
                };
                match download(release, data_dir, &mut report) {
                    Ok(_) => AppEvent::UpdateDownloaded,
                    Err(e) => AppEvent::UpdateFailed(e),
                }
            }
            (Job::Download, None) => {
                AppEvent::UpdateFailed("the new version is no longer offered".into())
            }
        };
        if proxy.send_event(event).is_err() {
            return;
        }
    }
}

#[cfg(target_os = "windows")]
pub fn show_error(text: &str) {
    use std::ptr::null_mut;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        MessageBoxW, MB_ICONERROR, MB_OK, MB_TOPMOST,
    };

    let text: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let title: Vec<u16> = "Nebula".encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        MessageBoxW(
            null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR | MB_TOPMOST,
        )
    };
}

#[cfg(not(target_os = "windows"))]
pub fn show_error(text: &str) {
    eprintln!("{text}");
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh folder holding the given files.
    fn folder(test: &str, files: &[(&str, &str)]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nebula-upd-{}-{test}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        for (name, text) in files {
            fs::write(dir.join(name), text).unwrap();
        }
        dir
    }

    fn text(dir: &Path, name: &str) -> Option<String> {
        fs::read_to_string(dir.join(name)).ok()
    }

    #[test]
    fn a_staged_update_replaces_the_exe_and_keeps_the_old_one() {
        let dir = folder("install", &[("Nebula.exe", "one"), (OLD_NAME, "zero")]);
        stage(&dir, b"two", &sha256_hex(b"two")).unwrap();
        install_over(&dir, &dir.join("Nebula.exe")).unwrap();
        assert_eq!(text(&dir, "Nebula.exe").as_deref(), Some("two"));
        assert_eq!(text(&dir, OLD_NAME).as_deref(), Some("one"));
        assert_eq!(text(&dir, NEW_NAME), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_damaged_download_changes_nothing() {
        let dir = folder("damaged", &[("Nebula.exe", "one")]);
        assert!(stage(&dir, b"two", &sha256_hex(b"other")).is_err());
        stage(&dir, b"two", &sha256_hex(b"two")).unwrap();
        fs::write(dir.join("update").join(STAGED_NAME), "tw").unwrap();
        assert!(install_over(&dir, &dir.join("Nebula.exe")).is_err());
        assert!(replace_exe(&dir.join("Nebula.exe"), b"two", "wrong").is_err());
        assert_eq!(text(&dir, "Nebula.exe").as_deref(), Some("one"));
        assert_eq!(text(&dir, NEW_NAME), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_swap_puts_the_exe_back() {
        let dir = folder("swap", &[("Nebula.exe", "one")]);
        let target = dir.join("Nebula.exe");
        assert!(swap(&dir.join("missing"), &target, &dir.join(OLD_NAME)).is_err());
        assert_eq!(text(&dir, "Nebula.exe").as_deref(), Some("one"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_lone_old_copy_survives_a_replacement() {
        let dir = folder("lone", &[(OLD_NAME, "zero")]);
        replace_exe(&dir.join("Nebula.exe"), b"two", &sha256_hex(b"two")).unwrap();
        assert_eq!(text(&dir, OLD_NAME).as_deref(), Some("zero"));
        assert_eq!(text(&dir, "Nebula.exe").as_deref(), Some("two"));
        assert!(replace_exe(&dir.join(OLD_NAME), b"two", &sha256_hex(b"two")).is_err());
        let _ = fs::remove_dir_all(&dir);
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
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn leftovers_go_only_while_another_copy_runs() {
        let files = [("Nebula.exe", "a"), (OLD_NAME, "b"), (NEW_NAME, "c")];
        let dir = folder("leftover", &files);
        remove_leftover_beside(&dir.join(OLD_NAME));
        remove_leftover_beside(&dir.join(NEW_NAME));
        remove_leftover_beside(&dir.join("gone.exe"));
        assert!(files.iter().all(|(name, _)| dir.join(name).is_file()));
        remove_leftover_beside(&dir.join("Nebula.exe"));
        assert!(dir.join("Nebula.exe").is_file());
        assert!(!dir.join(OLD_NAME).exists() && !dir.join(NEW_NAME).exists());
        let _ = fs::remove_dir_all(&dir);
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
            "assets": [{ "name": "Nebula.exe", "browser_download_url": "u",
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
        let dir = folder("website", &[]);
        let mut last = 0;
        download(&release, &dir, &mut |percent| last = percent).unwrap();
        assert_eq!(last, 100);
        // Whatever the API says, the check finds its answer.
        latest_release().unwrap();
        println!("found {}", release.version);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn versions_parse_with_or_without_v() {
        assert_eq!(parse_version("v0.2.0"), Some((0, 2, 0)));
        assert_eq!(parse_version("1.10.3"), Some((1, 10, 3)));
        assert_eq!(parse_version("0.2"), None);
        assert_eq!(parse_version("0.2.0-beta"), None);
        assert_eq!(parse_version(""), None);
    }

    #[test]
    fn only_strictly_newer_releases_count() {
        assert!(is_newer("v0.2.0", "0.1.0"));
        assert!(is_newer("v0.10.0", "0.9.9"));
        assert!(!is_newer("v0.2.0", "0.2.0"));
        assert!(!is_newer("v0.1.0", "0.2.0"));
        assert!(!is_newer("nightly", "0.2.0"));
    }

    #[test]
    fn sha256_matches_known_value() {
        assert_eq!(
            super::sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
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
            stage(&dir, b"two", &sha256_hex(b"two")).unwrap();
            let held = hold(&dir.join(locked));
            let error = install_over(&dir, &dir.join("Nebula.exe")).unwrap_err();
            drop(held);
            assert!(error.contains(message), "{error}");
            assert_eq!(text(&dir, "Nebula.exe").as_deref(), Some("one"));
            assert_eq!(text(&dir, NEW_NAME), None);
            // The download is still there for another try.
            install_over(&dir, &dir.join("Nebula.exe")).unwrap();
            assert_eq!(text(&dir, "Nebula.exe").as_deref(), Some("two"));
            assert!(!dir.join("update").join(STAGED_NAME).exists());
            assert!(!dir.join("update").join(DIGEST_NAME).exists());
            let _ = fs::remove_dir_all(&dir);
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
            let _ = fs::remove_dir_all(&dir);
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
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_copy_under_a_leftover_name_is_never_replaced() {
        let dir = folder("names", &[("nebula.NEW.exe", "one")]);
        for name in ["nebula.NEW.exe", "NEBULA.OLD.EXE"] {
            assert!(replace_exe(&dir.join(name), b"two", &sha256_hex(b"two")).is_err());
        }
        assert_eq!(text(&dir, "nebula.NEW.exe").as_deref(), Some("one"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_download_without_its_digest_is_not_installed() {
        let dir = folder("nodigest", &[("Nebula.exe", "one")]);
        let exe = dir.join("Nebula.exe");
        assert!(install_over(&dir, &exe).unwrap_err().contains("missing"));
        stage(&dir, b"two", &sha256_hex(b"two")).unwrap();
        fs::remove_file(dir.join("update").join(DIGEST_NAME)).unwrap();
        assert!(install_over(&dir, &exe).unwrap_err().contains("missing"));
        assert_eq!(text(&dir, "Nebula.exe").as_deref(), Some("one"));
        let _ = fs::remove_dir_all(&dir);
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
                "assets": [{ "name": "Nebula.exe", "browser_download_url": "u",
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
            serde_json::json!([{ "name": "Nebula.exe", "browser_download_url": "u" }]),
            serde_json::json!([{ "name": "Nebula.exe", "browser_download_url": "u",
                                 "digest": "md5:ab" }]),
        ] {
            let release = serde_json::json!({ "tag_name": "v9.0.0", "assets": assets });
            assert!(parse_release(&release, "0.1.0").is_err(), "{assets}");
            assert!(parse_release(&release, "9.0.0").unwrap().is_none());
        }
        assert!(parse_release(&serde_json::json!({}), "0.1.0").is_err());
    }
}
