//! Builds the PowerShell command that removes Nebula and everything it saved.

use std::{
    fs,
    path::{Path, PathBuf},
};

use crate::{accounts, setup};

/// Files Nebula itself puts in an install folder.
const INSTALLED_FILES: [&str; 3] = ["Nebula.exe", "Nebula.old.exe", "Nebula.lnk"];

#[derive(Debug, Default, PartialEq)]
struct Plan {
    paths: Vec<PathBuf>,
    dirs: Vec<PathBuf>,
}

fn plan(data_dir: &Path) -> Result<Plan, String> {
    let me = std::env::current_exe().map_err(|e| format!("could not find nebula.exe: {e}"))?;
    let known = setup::known_exes(&me);
    let scan = setup::scan_installs(&known)?.only_nebula(&known);

    let mut plan = Plan::default();
    plan.paths.push(data_dir.join(accounts::FILE_NAME));
    plan.paths.push(data_dir.to_path_buf());
    plan.paths
        .extend(scan.links.iter().map(|link| link.path.clone()));

    // No version kept data in the second folder, so it may belong to another app.
    for dir in [setup::documents_dir(), setup::default_dir().join("Nebula")] {
        if is_removable_folder(&dir) {
            plan.dirs.push(dir);
        }
    }

    let mut exes: Vec<PathBuf> = scan.installs.into_iter().map(|i| i.exe).collect();
    exes.push(me);
    for exe in exes {
        if let Some(dir) = exe.parent() {
            plan.paths.push(dir.join("Nebula.old.exe"));
            if is_removable_folder(dir) {
                plan.dirs.push(dir.to_path_buf());
            }
        }
        plan.paths.push(exe);
    }
    Ok(plan)
}

/// A folder is only deleted as a whole if it is named Nebula and holds nothing but
/// Nebula's own files. The name alone is not enough: a source checkout or a personal
/// folder can also be called "nebula", and an exe can sit in a shared folder.
fn is_removable_folder(dir: &Path) -> bool {
    let is_named_nebula = dir
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("Nebula"));
    if !is_named_nebula {
        return false;
    }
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

fn build_command(paths: &[PathBuf]) -> String {
    let list: Vec<String> = paths.iter().map(|p| quote(p)).collect();
    format!(
        "Remove-Item -LiteralPath {} -Recurse -Force -ErrorAction SilentlyContinue",
        list.join(",")
    )
}

/// The command the user runs in an administrator PowerShell after closing Nebula.
pub fn command(data_dir: &Path) -> Result<String, String> {
    let plan = plan(data_dir)?;
    let mut paths = plan.paths;
    paths.extend(plan.dirs);
    paths.sort();
    paths.dedup();
    Ok(build_command(&paths))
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
        let cmd = build_command(&[PathBuf::from(r"C:\Users\O'Neil\AppData\Roaming\Nebula")]);
        assert_eq!(
            cmd,
            r"Remove-Item -LiteralPath 'C:\Users\O''Neil\AppData\Roaming\Nebula' -Recurse -Force -ErrorAction SilentlyContinue"
        );
    }

    #[test]
    fn curly_apostrophes_cannot_end_the_quoted_path() {
        for c in ['\u{2018}', '\u{2019}', '\u{201a}', '\u{201b}'] {
            let path = PathBuf::from(format!(r"C:\O{c}; x"));
            assert_eq!(quote(&path), format!(r"'C:\O{c}{c}; x'"));
        }
    }

    #[test]
    fn an_install_folder_is_removed_whole() {
        assert!(is_removable_folder(&folder("empty", &[])));
        assert!(is_removable_folder(&folder(
            "install",
            &["Nebula.exe", "nebula.old.exe"]
        )));
    }

    #[test]
    fn a_folder_with_other_files_is_kept() {
        assert!(!is_removable_folder(&folder(
            "source",
            &["Nebula.exe", "Cargo.toml"]
        )));
        let with_subfolder = folder("subfolder", &["Nebula.exe"]);
        fs::create_dir(with_subfolder.join("src")).unwrap();
        assert!(!is_removable_folder(&with_subfolder));
    }

    #[test]
    fn only_nebula_named_folders_are_removed_whole() {
        let dir = folder("parent", &[]);
        assert!(!is_removable_folder(dir.parent().unwrap()));
        assert!(!is_removable_folder(Path::new(r"C:\does\not\exist\Nebula")));
    }

    #[test]
    fn command_lists_every_path() {
        let cmd = build_command(&[PathBuf::from(r"C:\a"), PathBuf::from(r"C:\b c")]);
        assert!(cmd.contains(r"'C:\a','C:\b c'"));
    }
}
