//! "Wipe all data" from the settings menu. Nebula removes everything it saved
//! (accounts, Discord login data, settings), every Nebula shortcut on the Desktop
//! and in the Start menu, and every Nebula.exe it can find, then closes.
//!
//! Those files are in use while Nebula runs, so a small PowerShell helper waits
//! for this process to exit and then deletes them. Paths reach the helper through
//! environment variables, never inside the script text.

use std::{
    path::{Path, PathBuf},
    process::Command,
};

use crate::{accounts, setup};

/// What the wipe removes: `paths` are deleted whole (files, or folders with
/// everything in them); `dirs` are removed only when they are empty afterwards.
#[derive(Debug, Default, PartialEq)]
pub struct Plan {
    pub paths: Vec<PathBuf>,
    pub dirs: Vec<PathBuf>,
}

/// Works out what to delete. Nothing is deleted here.
pub fn plan(data_dir: &Path) -> Result<Plan, String> {
    let me = std::env::current_exe().map_err(|e| format!("could not find nebula.exe: {e}"))?;
    let scan = setup::scan_installs(&setup::known_exes(&me))?;

    let mut plan = Plan::default();
    // The saved accounts are named first, so they are deleted even if the folder
    // below cannot be removed in full (for example while WebView2 still holds a file).
    plan.paths.push(data_dir.join(accounts::FILE_NAME));
    plan.paths.push(data_dir.to_path_buf());
    plan.paths.push(setup::documents_dir());
    for link in &scan.links {
        plan.paths.push(link.path.clone());
    }

    let mut exes: Vec<PathBuf> = scan.installs.into_iter().map(|i| i.exe).collect();
    exes.push(me);
    for exe in exes {
        if let Some(dir) = exe.parent() {
            plan.paths.push(dir.join("Nebula.old.exe"));
            plan.dirs.push(dir.to_path_buf());
        }
        plan.paths.push(exe);
    }
    Ok(plan)
}

/// Starts the helper that performs the wipe after this process exits. The
/// caller must close Nebula straight after this returns Ok.
#[cfg(target_os = "windows")]
pub fn start(data_dir: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const DETACHED_PROCESS: u32 = 0x0000_0008;

    let plan = plan(data_dir)?;
    let join = |items: &[PathBuf]| {
        items
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join("\n")
    };
    let script = r#"
try { Wait-Process -Id ([int]$env:NEB_PID) -Timeout 60 -ErrorAction Stop } catch {}
foreach ($p in ($env:NEB_PATHS -split "`n")) {
  for ($i = 0; $i -lt 40 -and $p -and (Test-Path -LiteralPath $p); $i++) {
    Remove-Item -LiteralPath $p -Recurse -Force -ErrorAction SilentlyContinue
    if (Test-Path -LiteralPath $p) { Start-Sleep -Milliseconds 300 }
  }
}
foreach ($d in ($env:NEB_DIRS -split "`n")) {
  if ($d -and (Test-Path -LiteralPath $d -PathType Container) -and -not (Get-ChildItem -LiteralPath $d -Force)) {
    Remove-Item -LiteralPath $d -Force -ErrorAction SilentlyContinue
  }
}
"#;
    Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-ExecutionPolicy", "Bypass", "-Command", script])
        .env("NEB_PID", std::process::id().to_string())
        .env("NEB_PATHS", join(&plan.paths))
        .env("NEB_DIRS", join(&plan.dirs))
        .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("could not start the wipe: {e}"))
}

#[cfg(not(target_os = "windows"))]
pub fn start(_data_dir: &Path) -> Result<(), String> {
    Err("Wipe all data is only available on Windows.".into())
}
