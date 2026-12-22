//! First-run setup. The first time Nebula starts (no setup-done.txt in the data
//! folder), the window shows the setup page (src/setup.html) instead of Discord.
//! When the user presses Begin on the last screen, this module checks for other
//! Nebula installs, saves their choices, copies nebula.exe to the chosen folder,
//! creates the shortcuts and removes older installs and their shortcuts.

use std::{
    fs,
    io,
    path::{Path, PathBuf},
    process::Command,
};

use serde_json::Value;

pub const HTML: &str = include_str!("setup.html");
const DONE_FILE: &str = "setup-done.txt";
const EXE_NAME: &str = "Nebula.exe";
const SELF_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Where nebula.exe goes by default: the per-user AppData\Local folder, which
/// needs no administrator rights.
pub fn default_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
}

/// The folder earlier versions installed into by default. Still searched, so
/// those installs are found and removed.
fn legacy_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Programs")
        .join("Nebula")
}

/// Every place a Nebula.exe may be installed, plus `extra` (the folder chosen
/// in setup) and the running copy.
pub fn known_exes(extra: &Path) -> Vec<PathBuf> {
    vec![
        default_dir().join(EXE_NAME),
        legacy_dir().join(EXE_NAME),
        documents_dir().join(EXE_NAME),
        extra.to_path_buf(),
    ]
}

pub fn documents_dir() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Documents")
        .join("Nebula")
}

pub fn is_done(data_dir: &Path) -> bool {
    data_dir.join(DONE_FILE).exists()
}

fn mark_done(data_dir: &Path) -> io::Result<()> {
    fs::write(data_dir.join(DONE_FILE), "done")
}

/// Sends the user back through setup. Only the "setup done" marker is removed;
/// accounts, saved settings and the Discord login data stay as they are.
pub fn reopen(data_dir: &Path) -> io::Result<()> {
    match fs::remove_file(data_dir.join(DONE_FILE)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// The choices from the setup page, checked before anything is written.
#[derive(Debug, PartialEq)]
pub struct Choices {
    pub theme: String,
    pub glass: bool,
    pub sidebar: bool,
    pub low_power: bool,
    pub vencord: bool,
    pub desktop_shortcut: bool,
    pub start_menu: bool,
    pub dir: PathBuf,
}

/// The location option the user picked in Dev Tools.
fn location(choice: &str, custom: &str) -> Result<PathBuf, String> {
    match choice {
        "default" => Ok(default_dir()),
        "documents" => Ok(documents_dir()),
        "custom" => {
            let path = PathBuf::from(custom.trim());
            if custom.trim().is_empty() || !path.is_absolute() {
                Err("Enter a full folder path, such as C:\\Games\\Nebula.".into())
            } else {
                Ok(path)
            }
        }
        _ => Err("Unknown install location.".into()),
    }
}

/// Reads the setup page's JSON. Only known values are accepted.
pub fn parse_choices(text: &str, known_theme: impl Fn(&str) -> Option<&'static str>) -> Result<Choices, String> {
    let v: Value = serde_json::from_str(text).map_err(|_| "Setup sent bad settings.".to_string())?;
    let flag = |k: &str, default: bool| v.get(k).and_then(Value::as_bool).unwrap_or(default);
    let theme = v
        .get("theme")
        .and_then(Value::as_str)
        .and_then(|t| known_theme(t))
        .ok_or("Unknown theme.")?;
    let dir = location(
        v.get("location").and_then(Value::as_str).unwrap_or("default"),
        v.get("customDir").and_then(Value::as_str).unwrap_or(""),
    )?;
    Ok(Choices {
        theme: theme.to_string(),
        glass: flag("glass", false),
        sidebar: flag("sidebar", false),
        low_power: flag("lowPower", true),
        vencord: flag("vencord", true),
        desktop_shortcut: flag("desktopShortcut", true),
        start_menu: flag("startMenu", true),
        dir,
    })
}

type Version = (u64, u64, u64);

/// "0.9.0" or "0.9.0.0" (the file version form) gives (0, 9, 0). Anything else is None.
pub fn parse_version(text: &str) -> Option<Version> {
    let mut parts = text.trim().trim_start_matches('v').split('.').map(|p| p.parse::<u64>().ok());
    Some((parts.next()??, parts.next()??, parts.next()??))
}

fn show_version(v: Version) -> String {
    format!("{}.{}.{}", v.0, v.1, v.2)
}

/// A Nebula.exe found in a known install place, with its version.
#[derive(Debug)]
pub struct Install {
    pub exe: PathBuf,
    pub version: Version,
}

/// A Desktop or Start menu shortcut whose target is a Nebula.exe.
#[derive(Debug)]
pub struct Link {
    pub path: PathBuf,
    pub target: PathBuf,
}

#[derive(Debug, Default)]
pub struct Scan {
    pub installs: Vec<Install>,
    pub links: Vec<Link>,
}

/// True when both paths name the same file. Falls back to a plain text
/// comparison when a path cannot be resolved.
fn same_path(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => a.as_os_str().eq_ignore_ascii_case(b.as_os_str()),
    }
}

/// Finds the Nebula shortcuts on the Desktop and in the Start menu, and reads the
/// version of each known Nebula.exe. PowerShell reads the shortcut files (.lnk),
/// and the known paths come in through an environment variable.
#[cfg(target_os = "windows")]
pub fn scan_installs(known_exes: &[PathBuf]) -> Result<Scan, String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let script = r#"
$ws = New-Object -ComObject WScript.Shell
$links = @()
$roots = @(@([Environment]::GetFolderPath('Desktop'), $false), @([Environment]::GetFolderPath('Programs'), $true))
foreach ($r in $roots) {
  Get-ChildItem -LiteralPath $r[0] -Filter *.lnk -Recurse:$r[1] -ErrorAction SilentlyContinue | ForEach-Object {
    $t = $ws.CreateShortcut($_.FullName).TargetPath
    if ($t -and [IO.Path]::GetFileName($t) -ieq 'Nebula.exe') { $links += [pscustomobject]@{ path = $_.FullName; target = $t } }
  }
}
$exes = @(@($env:NEB_KNOWN -split "`n") + @($links | ForEach-Object { $_.target })) | Where-Object { $_ } | Sort-Object -Unique
$installs = @()
foreach ($e in $exes) {
  if (Test-Path -LiteralPath $e -PathType Leaf) { $installs += [pscustomobject]@{ exe = $e; version = (Get-Item -LiteralPath $e).VersionInfo.FileVersion } }
}
[pscustomobject]@{ installs = @($installs); links = @($links) } | ConvertTo-Json -Depth 4 -Compress
"#;
    let known = known_exes
        .iter()
        .map(|p| p.display().to_string())
        .collect::<Vec<_>>()
        .join("\n");
    let output = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script])
        .env("NEB_KNOWN", known)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("could not run PowerShell: {e}"))?;
    if !output.status.success() {
        return Err("could not look for other Nebula installs".into());
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let v: Value = serde_json::from_str(text.trim()).map_err(|_| "could not read the install list".to_string())?;
    let installs = v["installs"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|i| {
                    Some(Install {
                        exe: PathBuf::from(i["exe"].as_str()?),
                        version: parse_version(i["version"].as_str()?)?,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let links = v["links"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|l| {
                    Some(Link {
                        path: PathBuf::from(l["path"].as_str()?),
                        target: PathBuf::from(l["target"].as_str()?),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(Scan { installs, links })
}

#[cfg(not(target_os = "windows"))]
pub fn scan_installs(_known_exes: &[PathBuf]) -> Result<Scan, String> {
    Ok(Scan::default())
}

/// Copies the running executable into `dir`. Skips the copy when it already runs from there.
pub fn install_exe(dir: &Path) -> Result<PathBuf, String> {
    let source = std::env::current_exe().map_err(|e| format!("could not find nebula.exe: {e}"))?;
    fs::create_dir_all(dir).map_err(|e| format!("could not create {}: {e}", dir.display()))?;
    let target = dir.join(EXE_NAME);
    if !same_path(&source, &target) {
        fs::copy(&source, &target).map_err(|e| format!("could not copy nebula.exe: {e}"))?;
    }
    Ok(target)
}

/// Creates a desktop shortcut and/or a Start menu shortcut. PowerShell reads the
/// paths from environment variables, so no path is put into a script.
#[cfg(target_os = "windows")]
pub fn create_shortcuts(exe: &Path, desktop: bool, start_menu: bool) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    if !desktop && !start_menu {
        return Ok(());
    }
    let script = r#"
$ws = New-Object -ComObject WScript.Shell
$folders = @()
if ($env:NEB_DESKTOP -eq '1') { $folders += [Environment]::GetFolderPath('Desktop') }
if ($env:NEB_START -eq '1') { $folders += [Environment]::GetFolderPath('Programs') }
foreach ($f in $folders) {
  $s = $ws.CreateShortcut((Join-Path $f 'Nebula.lnk'))
  $s.TargetPath = $env:NEB_EXE
  $s.WorkingDirectory = $env:NEB_DIR
  $s.IconLocation = $env:NEB_EXE + ',0'
  $s.Description = 'Nebula'
  $s.Save()
}
"#;
    let dir = exe.parent().unwrap_or(Path::new(""));
    let status = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script])
        .env("NEB_EXE", exe)
        .env("NEB_DIR", dir)
        .env("NEB_DESKTOP", if desktop { "1" } else { "0" })
        .env("NEB_START", if start_menu { "1" } else { "0" })
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| format!("could not run PowerShell: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err("could not create the shortcuts".into())
    }
}

#[cfg(not(target_os = "windows"))]
pub fn create_shortcuts(_exe: &Path, _desktop: bool, _start_menu: bool) -> Result<(), String> {
    Ok(())
}

/// Deletes an older install's Nebula.exe (and the leftover from its last update),
/// then its folder if that folder is now empty. The folder is never emptied by
/// force, so other files in it are not touched. A copy that is still running
/// cannot be deleted; that is reported and setup goes on.
fn remove_old_install(exe: &Path) {
    if let Err(e) = fs::remove_file(exe) {
        eprintln!("could not remove old Nebula at {}: {e}", exe.display());
        return;
    }
    if let Some(dir) = exe.parent() {
        let _ = fs::remove_file(dir.join("Nebula.old.exe"));
        let _ = fs::remove_dir(dir);
    }
}

/// Starts the installed nebula.exe from its own folder. The Close button on the
/// last setup screen uses this, and the caller closes the installer copy after it.
pub fn launch(exe: &Path) -> Result<(), String> {
    let mut command = Command::new(exe);
    if let Some(dir) = exe.parent() {
        command.current_dir(dir);
    }
    command
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("could not start {}: {e}", exe.display()))
}

/// Installs the app, removes other Nebula installs and their shortcuts, creates
/// the new shortcuts, saves every setting and marks setup done. Returns the path
/// of the installed nebula.exe. If another Nebula newer than this one is
/// installed, nothing is changed and an error is returned. The sidebar is saved
/// as on, but the caller only opens it once the user starts the installed copy.
pub fn finish(
    choices: &Choices,
    data_dir: &Path,
    save_theme: impl Fn(&Path, &str) -> io::Result<()>,
) -> Result<PathBuf, String> {
    let me = std::env::current_exe().map_err(|e| format!("could not find nebula.exe: {e}"))?;
    let mut known = known_exes(&choices.dir.join(EXE_NAME));
    known.push(me.clone());
    let scan = scan_installs(&known)?;
    let mine = parse_version(SELF_VERSION).unwrap_or((0, 0, 0));
    let newer = scan
        .installs
        .iter()
        .filter(|i| !same_path(&i.exe, &me) && i.version > mine)
        .max_by_key(|i| i.version);
    if let Some(newer) = newer {
        let dir = newer.exe.parent().unwrap_or(Path::new("")).display();
        return Err(format!(
            "A newer Nebula ({}) is already installed in {dir}. Use that one instead. Nothing was changed.",
            show_version(newer.version)
        ));
    }

    let exe = install_exe(&choices.dir)?;
    for link in scan.links.iter().filter(|l| !same_path(&l.target, &exe)) {
        if let Err(e) = fs::remove_file(&link.path) {
            eprintln!("could not remove shortcut {}: {e}", link.path.display());
        }
    }
    create_shortcuts(&exe, choices.desktop_shortcut, choices.start_menu)?;
    for old in scan
        .installs
        .iter()
        .filter(|i| !same_path(&i.exe, &exe) && !same_path(&i.exe, &me))
    {
        remove_old_install(&old.exe);
    }

    let err = |e: io::Error| format!("could not save settings: {e}");
    fs::create_dir_all(data_dir).map_err(err)?;
    save_theme(data_dir, &choices.theme).map_err(err)?;
    crate::glass::save(data_dir, choices.glass).map_err(err)?;
    fs::write(crate::dock::path(data_dir), if choices.sidebar { "on" } else { "off" }).map_err(err)?;
    fs::write(data_dir.join("throttle.txt"), if choices.low_power { "on" } else { "off" }).map_err(err)?;
    let no_vencord = data_dir.join("no-vencord");
    if choices.vencord {
        let _ = fs::remove_file(&no_vencord);
    } else {
        fs::write(&no_vencord, "").map_err(err)?;
    }
    mark_done(data_dir).map_err(err)?;
    Ok(exe)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn theme(id: &str) -> Option<&'static str> {
        ["nebula", "rose"].into_iter().find(|t| *t == id)
    }

    #[test]
    fn parses_defaults_and_choices() {
        let c = parse_choices(r#"{"theme":"rose","glass":true,"location":"default"}"#, theme).unwrap();
        assert_eq!(c.theme, "rose");
        assert!(c.glass);
        assert!(!c.sidebar);
        assert!(c.low_power);
        assert!(c.vencord);
        assert!(c.desktop_shortcut);
        assert!(c.start_menu);
    }

    #[test]
    fn shortcut_choices_can_be_turned_off() {
        let c = parse_choices(r#"{"theme":"nebula","desktopShortcut":false,"startMenu":false}"#, theme).unwrap();
        assert!(!c.desktop_shortcut);
        assert!(!c.start_menu);
    }

    #[test]
    fn rejects_unknown_theme_and_bad_custom_path() {
        assert!(parse_choices(r#"{"theme":"evil"}"#, theme).is_err());
        assert!(parse_choices(r#"{"theme":"nebula","location":"custom","customDir":"relative"}"#, theme).is_err());
        assert!(parse_choices(r#"{"theme":"nebula","location":"custom","customDir":""}"#, theme).is_err());
        assert!(parse_choices("not json", theme).is_err());
    }

    #[test]
    fn custom_path_is_used_when_absolute() {
        let c = parse_choices(
            r#"{"theme":"nebula","location":"custom","customDir":"D:\\Apps\\Nebula"}"#,
            theme,
        )
        .unwrap();
        assert_eq!(c.dir, PathBuf::from("D:\\Apps\\Nebula"));
    }

    #[test]
    fn versions_compare_as_numbers() {
        assert_eq!(parse_version("0.9.0"), Some((0, 9, 0)));
        assert_eq!(parse_version("0.9.0.0"), Some((0, 9, 0)));
        assert_eq!(parse_version("v1.10.2"), Some((1, 10, 2)));
        assert!(parse_version("0.10.0") > parse_version("0.9.0"));
        assert_eq!(parse_version("0.9"), None);
        assert_eq!(parse_version(""), None);
    }
}
