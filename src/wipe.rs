//! Builds the PowerShell command that removes Nebula and everything it saved.

use std::{
    fs,
    path::{Path, PathBuf},
};

use crate::{accounts, setup, updater};

/// Files Nebula itself puts in an install folder.
const INSTALLED_FILES: [&str; 4] = [
    "Nebula.exe",
    updater::OLD_NAME,
    updater::NEW_NAME,
    "Nebula.lnk",
];

#[derive(Debug, Default, PartialEq)]
struct Plan {
    /// Nebula's own files, removed one by one.
    files: Vec<PathBuf>,
    /// Nebula's data, removed with everything in it.
    data: Vec<PathBuf>,
    /// Install folders, removed only if that leaves them empty.
    dirs: Vec<PathBuf>,
}

fn plan(data_dir: &Path) -> Result<Plan, String> {
    let me = std::env::current_exe().map_err(|e| format!("could not find nebula.exe: {e}"))?;
    let known = setup::known_exes(&me);
    let scan = setup::scan_installs(&known)?.only_nebula(&known);

    let mut plan = Plan::default();
    plan.files.push(data_dir.join(accounts::FILE_NAME));
    plan.data.push(data_dir.to_path_buf());
    plan.files
        .extend(scan.links.iter().map(|link| link.path.clone()));

    // No version kept data in the second folder, so it may belong to another app.
    for dir in [setup::documents_dir(), setup::default_dir().join("Nebula")] {
        plan.add_folder(&dir);
    }

    let mut exes: Vec<PathBuf> = scan.installs.into_iter().map(|i| i.exe).collect();
    exes.push(me);
    for exe in exes {
        if let Some(dir) = exe.parent() {
            plan.files.push(dir.join(updater::OLD_NAME));
            plan.files.push(dir.join(updater::NEW_NAME));
            plan.add_folder(dir);
        }
        plan.files.push(exe);
    }
    Ok(plan)
}

impl Plan {
    /// Only a folder named Nebula is removed, and only once it is empty. Nebula's files in
    /// it are listed if it holds nothing else: the name alone is not enough, as a source
    /// checkout or a personal folder can also be called "nebula".
    fn add_folder(&mut self, dir: &Path) {
        let is_named_nebula = dir
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("Nebula"));
        if !is_named_nebula || !dir.is_dir() {
            return;
        }
        if holds_only_nebula(dir) {
            self.files
                .extend(INSTALLED_FILES.iter().map(|file| dir.join(file)));
        }
        self.dirs.push(dir.to_path_buf());
    }
}

fn holds_only_nebula(dir: &Path) -> bool {
    let Ok(mut entries) = fs::read_dir(dir) else {
        return false;
    };
    entries.all(|entry| {
        entry.is_ok_and(|entry| {
            let is_file = entry.file_type().is_ok_and(|kind| kind.is_file());
            let name = entry.file_name();
            is_file
                && INSTALLED_FILES
                    .iter()
                    .any(|known| name.eq_ignore_ascii_case(known))
        })
    })
}

/// PowerShell also ends a quoted text at a curly apostrophe, so those are doubled as well.
fn quote(path: &Path) -> String {
    let mut quoted = String::from("'");
    for c in path.display().to_string().chars() {
        if matches!(c, '\'' | '\u{2018}'..='\u{201b}') {
            quoted.push(c);
        }
        quoted.push(c);
    }
    quoted.push('\'');
    quoted
}

fn list(paths: &[PathBuf]) -> String {
    let mut paths = paths.to_vec();
    paths.sort();
    paths.dedup();
    let quoted: Vec<String> = paths.iter().map(|p| quote(p)).collect();
    quoted.join(",")
}

/// One line of PowerShell. Folders are deleted with a call that fails unless they are
/// empty, so files added after the command was made are safe. What stays is printed.
fn build_command(plan: &Plan) -> String {
    let mut steps = Vec::new();
    if !plan.files.is_empty() {
        steps.push(format!(
            "Remove-Item -LiteralPath {} -Force -ErrorAction SilentlyContinue",
            list(&plan.files)
        ));
    }
    if !plan.data.is_empty() {
        steps.push(format!(
            "Remove-Item -LiteralPath {} -Recurse -Force -ErrorAction SilentlyContinue",
            list(&plan.data)
        ));
    }
    if !plan.dirs.is_empty() {
        steps.push(format!(
            "foreach ($d in {}) {{ if (Test-Path -LiteralPath $d) {{ try {{ [IO.Directory]::Delete($d) }} catch {{ \"Kept $d, which is not empty:\"; Get-ChildItem -LiteralPath $d -Force | ForEach-Object {{ \"  $($_.Name)\" }} }} }} }}",
            list(&plan.dirs)
        ));
    }
    let removed: Vec<PathBuf> = plan.files.iter().chain(&plan.data).cloned().collect();
    if !removed.is_empty() {
        steps.push(format!(
            "foreach ($p in {}) {{ if (Test-Path -LiteralPath $p) {{ \"Could not remove $p\" }} }}",
            list(&removed)
        ));
    }
    steps.join("; ")
}

/// The command the user runs in an administrator PowerShell after closing Nebula.
pub fn command(data_dir: &Path) -> Result<String, String> {
    Ok(build_command(&plan(data_dir)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh folder named `Nebula` holding the given files.
    fn folder(test: &str, files: &[&str]) -> PathBuf {
        let root = std::env::temp_dir().join(format!("nebula-wipe-{}-{test}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let dir = root.join("Nebula");
        fs::create_dir_all(&dir).unwrap();
        for file in files {
            fs::write(dir.join(file), "").unwrap();
        }
        dir
    }

    #[test]
    fn command_quotes_paths_and_escapes_apostrophes() {
        let cmd = build_command(&Plan {
            data: vec![PathBuf::from(r"C:\Users\O'Neil\AppData\Roaming\Nebula")],
            ..Plan::default()
        });
        assert!(cmd.starts_with(
            r"Remove-Item -LiteralPath 'C:\Users\O''Neil\AppData\Roaming\Nebula' -Recurse -Force -ErrorAction SilentlyContinue"
        ));
    }

    #[test]
    fn curly_apostrophes_cannot_end_the_quoted_path() {
        for c in ['\u{2018}', '\u{2019}', '\u{201a}', '\u{201b}'] {
            let path = PathBuf::from(format!(r"C:\O{c}; x"));
            assert_eq!(quote(&path), format!(r"'C:\O{c}{c}; x'"));
        }
    }

    fn planned(dir: &Path) -> Plan {
        let mut plan = Plan::default();
        plan.add_folder(dir);
        plan
    }

    #[test]
    fn a_folder_of_only_nebula_files_lists_them() {
        let dir = folder("install", &["Nebula.exe", "nebula.old.exe"]);
        let plan = planned(&dir);
        assert!(plan.files.contains(&dir.join("Nebula.exe")));
        assert_eq!(plan.dirs, [dir]);
    }

    #[test]
    fn a_folder_with_other_files_lists_none_of_its_files() {
        assert!(planned(&folder("source", &["Nebula.exe", "Cargo.toml"]))
            .files
            .is_empty());
        let with_subfolder = folder("subfolder", &["Nebula.exe"]);
        fs::create_dir(with_subfolder.join("src")).unwrap();
        assert!(planned(&with_subfolder).files.is_empty());
    }

    #[test]
    fn only_existing_nebula_named_folders_are_removed() {
        let dir = folder("parent", &[]);
        assert_eq!(planned(dir.parent().unwrap()), Plan::default());
        assert_eq!(
            planned(Path::new(r"C:\does\not\exist\Nebula")),
            Plan::default()
        );
    }

    #[cfg(windows)]
    #[test]
    fn files_added_after_the_command_was_made_survive_it() {
        let dir = folder("O'Neil run", &["Nebula.exe"]);
        let empty = folder("run-empty", &["Nebula.exe"]);
        let mut plan = planned(&dir);
        plan.add_folder(&empty);
        fs::write(dir.join("notes.txt"), "mine").unwrap();

        let output =
            std::process::Command::new(setup::system_exe(r"WindowsPowerShell\v1.0\powershell.exe"))
                .args(["-NoProfile", "-NonInteractive", "-Command"])
                .arg(build_command(&plan))
                .output()
                .unwrap();
        let printed = String::from_utf8_lossy(&output.stdout);

        assert!(!dir.join("Nebula.exe").exists() && !empty.exists());
        assert!(dir.join("notes.txt").is_file());
        assert!(
            printed.contains("Kept ") && printed.contains("notes.txt"),
            "{printed}"
        );
        assert!(!printed.contains("Could not remove"), "{printed}");
    }
}
