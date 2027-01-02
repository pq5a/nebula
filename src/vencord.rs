use std::{
    borrow::Cow,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

use serde_json::{Map, Value};

use crate::updater::{agent, download_agent, sha256_hex};

const RELEASE_API: &str = "https://api.github.com/repos/Vendicated/Vencord/releases/tags/devbuild";
const DOWNLOAD_BASE: &str = "https://github.com/Vendicated/Vencord/releases/download/devbuild/";
const USER_AGENT: &str = "Nebula";
const MAX_JSON_BYTES: u64 = 1024 * 1024;
const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;

const JS: &str = "browser.js";
const CSS: &str = "browser.css";
const LEGAL: &str = "browser.js.LEGAL.txt";
const FILES: [&str; 3] = [JS, CSS, LEGAL];

const NEBULA_CSS: &str = r#"
button, [role="button"], a[role="button"] { transition: none !important; }
"#;

const BUNDLE_GLOBAL_DECL: &str = "var Vencord=";

pub struct Bundle {
    pub js: Cow<'static, str>,
    pub css: Cow<'static, str>,
}

pub fn embedded() -> Bundle {
    Bundle {
        js: Cow::Borrowed(include_str!("../vendor/vencord.browser.js")),
        css: Cow::Borrowed(include_str!("../vendor/vencord.browser.css")),
    }
}

pub fn load_cached(data_dir: &Path) -> Option<Bundle> {
    let root = data_dir.join("vencord");
    let version = fs::read_to_string(root.join("current.txt")).ok()?;
    let version = version.trim();
    if version.is_empty() || !version.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let dir = root.join("versions").join(version);
    let digests: Value = serde_json::from_slice(&fs::read(dir.join("digests.json")).ok()?).ok()?;

    let read = |name: &str| -> Option<String> {
        let bytes = fs::read(dir.join(name)).ok()?;
        (digests.get(name)?.as_str()? == sha256_hex(&bytes))
            .then(|| String::from_utf8(bytes).ok())
            .flatten()
    };
    Some(Bundle {
        js: Cow::Owned(read(JS)?),
        css: Cow::Owned(read(CSS)?),
    })
}

pub fn update(data_dir: &Path) -> Result<bool, String> {
    let agent = agent()?;

    let release: Value = serde_json::from_reader(
        agent
            .get(RELEASE_API)
            .set("User-Agent", USER_AGENT)
            .set("Accept", "application/vnd.github+json")
            .call()
            .map_err(|e| format!("release lookup failed: {e}"))?
            .into_reader()
            .take(MAX_JSON_BYTES),
    )
    .map_err(|e| format!("release lookup returned invalid JSON: {e}"))?;

    let assets = release["assets"]
        .as_array()
        .ok_or("release has no asset list")?;
    let mut expected = Vec::with_capacity(FILES.len());
    for name in FILES {
        let digest = assets
            .iter()
            .find(|a| a["name"].as_str() == Some(name))
            .and_then(|a| a["digest"].as_str())
            .and_then(|d| d.strip_prefix("sha256:"))
            .ok_or_else(|| format!("no sha256 digest published for {name}"))?;
        expected.push((name, digest.to_owned()));
    }

    // The version covers every file, so a release that only changes the CSS is picked up.
    let all_digests: String = expected.iter().map(|(_, digest)| digest.as_str()).collect();
    let version = sha256_hex(all_digests.as_bytes());
    let root = data_dir.join("vencord");
    if fs::read_to_string(root.join("current.txt")).ok().as_deref() == Some(version.as_str())
        && load_cached(data_dir).is_some()
    {
        return Ok(false);
    }

    let staging = root.join("versions").join(format!(".staging-{version}"));
    let _ = fs::remove_dir_all(&staging);
    let result = download_agent()
        .and_then(|agent| stage(&agent, &expected, &staging))
        .and_then(|()| check(&staging))
        .and_then(|()| activate(&root, &staging, &version));
    if result.is_err() {
        let _ = fs::remove_dir_all(&staging);
    }
    result.map(|()| true)
}

fn stage(agent: &ureq::Agent, expected: &[(&str, String)], staging: &Path) -> Result<(), String> {
    fs::create_dir_all(staging).map_err(|e| format!("cannot create staging directory: {e}"))?;
    let mut digests = Map::new();
    for (name, want) in expected {
        let bytes = download(agent, &format!("{DOWNLOAD_BASE}{name}"))?;
        let got = sha256_hex(&bytes);
        if got != *want {
            return Err(format!(
                "{name} failed digest check (expected {want}, got {got})"
            ));
        }
        fs::write(staging.join(name), &bytes).map_err(|e| format!("cannot write {name}: {e}"))?;
        digests.insert((*name).to_owned(), Value::String(got));
    }
    let json = serde_json::to_vec(&Value::Object(digests)).map_err(|e| e.to_string())?;
    fs::write(staging.join("digests.json"), json).map_err(|e| format!("cannot write digests: {e}"))
}

/// A build Nebula cannot put into a page must not replace one that works.
fn check(staging: &Path) -> Result<(), String> {
    let js = fs::read_to_string(staging.join(JS)).map_err(|e| format!("cannot read {JS}: {e}"))?;
    globalize(&js).map(|_| ())
}

fn activate(root: &Path, staging: &Path, version: &str) -> Result<(), String> {
    let versions = root.join("versions");
    let final_dir = versions.join(version);
    let _ = fs::remove_dir_all(&final_dir);
    fs::rename(staging, &final_dir).map_err(|e| format!("cannot install version: {e}"))?;

    let pointer = root.join("current.txt");
    let tmp = root.join("current.txt.tmp");
    let mut file = fs::File::create(&tmp).map_err(|e| e.to_string())?;
    file.write_all(version.as_bytes())
        .map_err(|e| e.to_string())?;
    file.sync_all().map_err(|e| e.to_string())?;
    drop(file);
    fs::rename(&tmp, &pointer).map_err(|e| format!("cannot activate version: {e}"))?;

    if let Ok(entries) = fs::read_dir(&versions) {
        for entry in entries.flatten() {
            if entry.file_name().to_string_lossy() != version {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
    }
    Ok(())
}

fn download(agent: &ureq::Agent, url: &str) -> Result<Vec<u8>, String> {
    let resp = agent
        .get(url)
        .set("User-Agent", USER_AGENT)
        .call()
        .map_err(|e| format!("download failed ({url}): {e}"))?;
    let mut buf = Vec::new();
    resp.into_reader()
        .take(MAX_FILE_BYTES)
        .read_to_end(&mut buf)
        .map_err(|e| format!("download interrupted ({url}): {e}"))?;
    Ok(buf)
}

pub fn spawn_update(data_dir: PathBuf) {
    std::thread::spawn(move || {
        if let Err(e) = update(&data_dir) {
            eprintln!("Vencord update skipped: {e}");
        }
    });
}

/// The script that runs Vencord: the downloaded build, or the built-in one if that is unusable.
pub fn script(data_dir: &Path) -> Result<String, String> {
    if let Some(bundle) = load_cached(data_dir) {
        match init_script(&bundle) {
            Ok(script) => return Ok(script),
            Err(e) => eprintln!("the downloaded Vencord cannot be used: {e}"),
        }
    }
    init_script(&embedded())
}

pub fn init_script(bundle: &Bundle) -> Result<String, String> {
    let css = format!("{}\n{NEBULA_CSS}", bundle.css);
    let bundle_js = globalize(&bundle.js)?;
    Ok(format!(
        r#"(function () {{
  "use strict";
  var host = location.hostname;
  if (host !== "discord.com" && !host.endsWith(".discord.com")) return;
  if (window.__nebulaInjected) return;
  window.__nebulaInjected = true;

  var addCss = function () {{
    var style = document.createElement("style");
    style.id = "nebula-vencord-css";
    style.textContent = {css};
    (document.head || document.documentElement).appendChild(style);
  }};
  if (document.documentElement) addCss();
  else document.addEventListener("DOMContentLoaded", addCss, {{ once: true }});

{bundle_js}
}})();
"#,
        css = Value::from(css),
    ))
}

fn globalize(js: &str) -> Result<String, String> {
    let pos = js
        .find(BUNDLE_GLOBAL_DECL)
        .ok_or("Vencord bundle has no `var Vencord=` declaration")?;
    if pos >= 512 || js[pos + BUNDLE_GLOBAL_DECL.len()..].contains(BUNDLE_GLOBAL_DECL) {
        return Err("unexpected layout of the Vencord bundle".into());
    }
    Ok(format!(
        "{}window.Vencord={}",
        &js[..pos],
        &js[pos + BUNDLE_GLOBAL_DECL.len()..]
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_bundle_builds_a_script() {
        let script = init_script(&embedded()).expect("embedded bundle must be valid");
        assert!(script.contains("window.Vencord="));
        assert!(script.contains("nebula-vencord-css"));
    }

    #[test]
    fn globalize_rejects_unexpected_layouts() {
        assert!(globalize("no declaration here").is_err());
        assert!(globalize(&format!("{}{}", "x".repeat(600), BUNDLE_GLOBAL_DECL)).is_err());
        assert!(globalize("var Vencord=1;var Vencord=2;").is_err());
    }

    /// Puts a build where a download would end up.
    fn install(data_dir: &Path, js: &str) {
        let version = "ab12";
        let dir = data_dir.join("vencord").join("versions").join(version);
        let _ = fs::remove_dir_all(data_dir);
        fs::create_dir_all(&dir).unwrap();
        let digest = |text: &str| Value::from(sha256_hex(text.as_bytes()));
        let digests = serde_json::json!({ JS: digest(js), CSS: digest("") });
        fs::write(dir.join(JS), js).unwrap();
        fs::write(dir.join(CSS), "").unwrap();
        fs::write(dir.join("digests.json"), digests.to_string()).unwrap();
        fs::write(data_dir.join("vencord").join("current.txt"), version).unwrap();
    }

    #[test]
    fn a_download_with_another_layout_is_not_used() {
        let dir = std::env::temp_dir().join(format!("nebula-vencord-{}", std::process::id()));
        let built_in = init_script(&embedded());
        install(&dir, "var Vencord=1;");
        assert!(script(&dir).unwrap().contains("window.Vencord=1;"));
        install(&dir, "let Vencord=1;");
        assert!(load_cached(&dir).is_some());
        assert_eq!(script(&dir), built_in);

        fs::write(dir.join(JS), "let Vencord=1;").unwrap();
        assert!(check(&dir).is_err());
        fs::write(dir.join(JS), "var Vencord=1;").unwrap();
        assert!(check(&dir).is_ok());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore]
    fn live_update_installs_and_then_skips() {
        let dir = std::env::temp_dir().join(format!("nebula-live-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);

        assert_eq!(update(&dir), Ok(true));
        let cached = load_cached(&dir).expect("downloaded bundle must verify");
        assert!(cached.js.contains("var Vencord=") || cached.js.contains("window.Vencord="));
        assert_eq!(
            update(&dir),
            Ok(false),
            "second run should find nothing new"
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
