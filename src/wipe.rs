//! Builds the PowerShell command that removes Nebula and everything it saved.

use std::{
    fs,
    path::{Path, PathBuf},
};

use crate::{accounts, setup, shortcuts::Folders, updater};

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
    let me = setup::current_exe()?;
    let known = setup::known_exes(&me);
    let scan = setup::scan_installs(&known, &Folders::of_user())?.only_nebula(&known);
    // Folders a copy may have left its files in, with no Nebula.exe that the search would find.
    // No version kept data in the last one, so it may belong to another app.
    let dirs = [
        setup::documents_dir(),
        setup::legacy_dir(),
        setup::default_dir().join("Nebula"),
    ];
    Ok(plan_for(data_dir, me, scan, &dirs, setup::is_nebula))
}

/// `scan` holds only what may be deleted. `is_nebula` says so for an exe in one of `dirs`.
fn plan_for(
    data_dir: &Path,
    me: PathBuf,
    scan: setup::Scan,
    dirs: &[PathBuf],
    is_nebula: impl Fn(&Path) -> bool,
) -> Plan {
    let mut plan = Plan::default();
    plan.files.push(data_dir.join(accounts::FILE_NAME));
    plan.data.push(data_dir.to_path_buf());
    plan.files
        .extend(scan.links.iter().map(|link| link.path.clone()));
    for dir in dirs {
        plan.add_folder(dir, &is_nebula);
    }

    let mut exes: Vec<PathBuf> = scan.installs.into_iter().map(|i| i.exe).collect();
    exes.push(me);
    for exe in exes {
        if let Some(dir) = exe.parent() {
            plan.files.push(dir.join(updater::OLD_NAME));
            plan.files.push(dir.join(updater::NEW_NAME));
            plan.add_folder(dir, &is_nebula);
        }
        plan.files.push(exe);
    }
    plan
}

impl Plan {
    /// Only a folder named Nebula is removed, and only once it is empty. Nebula's files in
    /// it are listed if it holds nothing else: the name alone is not enough, as a source
    /// checkout, a personal folder or another app can also be called "nebula".
    fn add_folder(&mut self, dir: &Path, is_nebula: impl Fn(&Path) -> bool) {
        if !setup::is_nebula_dir(dir) || !dir.is_dir() {
            return;
        }
        if holds_only_nebula(dir, is_nebula) {
            self.files
                .extend(INSTALLED_FILES.iter().map(|file| dir.join(file)));
        }
        self.dirs.push(dir.to_path_buf());
    }
}

fn holds_only_nebula(dir: &Path, is_nebula: impl Fn(&Path) -> bool) -> bool {
    let Ok(mut entries) = fs::read_dir(dir) else {
        return false;
    };
    entries.all(|entry| {
        entry.is_ok_and(|entry| {
            let is_file = entry.file_type().is_ok_and(|kind| kind.is_file());
            let name = entry.file_name();
            let path = entry.path();
            let is_exe = path
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"));
            is_file
                && INSTALLED_FILES
                    .iter()
                    .any(|known| name.eq_ignore_ascii_case(known))
                && (!is_exe || is_nebula(&path))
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

    /// A fresh folder named `Nebula`, in one that is removed afterwards.
    struct Folder(PathBuf);

    impl std::ops::Deref for Folder {
        type Target = Path;
        fn deref(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(self.0.parent().unwrap());
        }
    }

    fn folder(test: &str, files: &[&str]) -> Folder {
        let root = std::env::temp_dir().join(format!("nebula-wipe-{}-{test}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let dir = root.join("Nebula");
        fs::create_dir_all(&dir).unwrap();
        for file in files {
            fs::write(dir.join(file), "").unwrap();
        }
        Folder(dir)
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
        plan.add_folder(dir, |_| true);
        plan
    }

    #[test]
    fn a_folder_of_only_nebula_files_lists_them() {
        let dir = folder("install", &["Nebula.exe", "nebula.old.exe"]);
        let plan = planned(&dir);
        assert!(plan.files.contains(&dir.join("Nebula.exe")));
        assert_eq!(plan.dirs, [dir.to_path_buf()]);
    }

    #[test]
    fn another_app_called_nebula_keeps_its_files() {
        let dir = folder("vpn", &["Nebula.exe"]);
        let mut plan = Plan::default();
        plan.add_folder(&dir, |_| false);
        assert!(plan.files.is_empty());
        // The files here say nothing about themselves, which is not enough either.
        let mut plan = Plan::default();
        plan.add_folder(&dir, setup::is_nebula);
        assert!(plan.files.is_empty());
    }

    #[test]
    fn a_plan_holds_the_data_this_copy_and_what_was_found() {
        let data = folder("plan-data", &[]);
        let leftover = folder("plan-left", &["Nebula.old.exe"]);
        let other = folder("plan-other", &["Nebula.exe"]);
        let own = folder("plan-own", &["Nebula.exe", "notes.txt"]);
        let me = own.join("Nebula.exe");
        let dirs = [leftover.to_path_buf(), other.to_path_buf()];
        let is_nebula = |path: &Path| !path.starts_with(&*other);
        let plan = plan_for(&data, me.clone(), setup::Scan::default(), &dirs, is_nebula);

        assert_eq!(plan.data, [data.to_path_buf()]);
        assert!(plan.files.contains(&me));
        assert!(plan.files.contains(&leftover.join(updater::OLD_NAME)));
        assert!(!plan.files.iter().any(|file| file.starts_with(&*other)));
        assert!(!plan.files.contains(&own.join("notes.txt")));
        // These are only removed if they are empty by then.
        assert_eq!(plan.dirs.len(), 3);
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
        plan.add_folder(&empty, |_| true);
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
