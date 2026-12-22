//! First-run setup. The first time Nebula starts (no setup-done.txt in the data
//! folder), the window shows the setup page (src/setup.html) instead of Discord.
//! When the user presses Begin on the last screen, this module saves their choices,
//! copies nebula.exe to the chosen folder and creates the shortcuts.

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

/// Where nebula.exe goes by default: the per-user "Programs" folder, which
/// needs no administrator rights.
pub fn default_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Programs")
        .join("Nebula")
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
        start_menu: flag("startMenu", true),
        dir,
    })
}

/// Copies the running executable into `dir`. Skips the copy when it already runs from there.
pub fn install_exe(dir: &Path) -> Result<PathBuf, String> {
    let source = std::env::current_exe().map_err(|e| format!("could not find nebula.exe: {e}"))?;
    fs::create_dir_all(dir).map_err(|e| format!("could not create {}: {e}", dir.display()))?;
    let target = dir.join(EXE_NAME);
    let same = match (fs::canonicalize(&source), fs::canonicalize(&target)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    };
    if !same {
        fs::copy(&source, &target).map_err(|e| format!("could not copy nebula.exe: {e}"))?;
    }
    Ok(target)
}

/// Creates a desktop shortcut, and a Start menu shortcut when asked. PowerShell
/// reads the paths from environment variables, so no path is put into a script.
#[cfg(target_os = "windows")]
pub fn create_shortcuts(exe: &Path, start_menu: bool) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let script = r#"
$ws = New-Object -ComObject WScript.Shell
$folders = @([Environment]::GetFolderPath('Desktop'))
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
pub fn create_shortcuts(_exe: &Path, _start_menu: bool) -> Result<(), String> {
    Ok(())
}

/// Installs the app, creates the shortcuts, saves every setting and marks setup
/// done. The sidebar is saved as on, but the caller only opens it once setup is done.
pub fn finish(
    choices: &Choices,
    data_dir: &Path,
    save_theme: impl Fn(&Path, &str) -> io::Result<()>,
) -> Result<(), String> {
    let exe = install_exe(&choices.dir)?;
    create_shortcuts(&exe, choices.start_menu)?;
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
    mark_done(data_dir).map_err(err)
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
        assert!(c.start_menu);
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
}
