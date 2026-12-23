
use std::{
    path::{Path, PathBuf},
};

use crate::{accounts, setup};

#[derive(Debug, Default, PartialEq)]
pub struct Plan {
    pub paths: Vec<PathBuf>,
    pub dirs: Vec<PathBuf>,
}

pub fn plan(data_dir: &Path) -> Result<Plan, String> {
    let me = std::env::current_exe().map_err(|e| format!("could not find nebula.exe: {e}"))?;
    let scan = setup::scan_installs(&setup::known_exes(&me))?;

    let mut plan = Plan::default();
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
            // Only a folder that is itself named Nebula is ever deleted as a whole.
            // An exe can sit directly in a shared folder such as AppData\Local.
            if is_nebula_folder(dir) {
                plan.dirs.push(dir.to_path_buf());
            }
        }
        plan.paths.push(exe);
    }
    Ok(plan)
}

/// True when the folder's own name is Nebula.
pub fn is_nebula_folder(dir: &Path) -> bool {
    dir.file_name().map_or(false, |name| name.eq_ignore_ascii_case("Nebula"))
}

/// Quotes one path for PowerShell as a single-quoted literal.
fn quote(path: &Path) -> String {
    format!("'{}'", path.display().to_string().replace('\'', "''"))
}

/// One PowerShell line that removes every path, each with -LiteralPath.
pub fn build_command(paths: &[PathBuf]) -> String {
    let list: Vec<String> = paths.iter().map(|p| quote(p)).collect();
    format!(
        "Remove-Item -LiteralPath {} -Recurse -Force -ErrorAction SilentlyContinue",
        list.join(",")
    )
}

/// The command the user runs in an administrator PowerShell after closing Nebula.
/// Covers Roaming and Local app data, the installed exe copies, shortcuts and folders.
pub fn command(data_dir: &Path) -> Result<String, String> {
    let plan = plan(data_dir)?;
    let mut paths = plan.paths;
    for var in ["APPDATA", "LOCALAPPDATA"] {
        if let Some(base) = std::env::var_os(var) {
            paths.push(PathBuf::from(base).join("Nebula"));
        }
    }
    paths.extend(plan.dirs);
    paths.sort();
    paths.dedup();
    Ok(build_command(&paths))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_quotes_paths_and_escapes_apostrophes() {
        let cmd = build_command(&[PathBuf::from(r"C:\Users\O'Neil\AppData\Roaming\Nebula")]);
        assert_eq!(
            cmd,
            r"Remove-Item -LiteralPath 'C:\Users\O''Neil\AppData\Roaming\Nebula' -Recurse -Force -ErrorAction SilentlyContinue"
        );
    }

    #[test]
    fn only_nebula_named_folders_are_deleted_whole() {
        assert!(is_nebula_folder(Path::new(r"C:\Users\L\AppData\Local\Nebula")));
        assert!(is_nebula_folder(Path::new(r"C:\Users\L\AppData\Local\Programs\nebula")));
        assert!(!is_nebula_folder(Path::new(r"C:\Users\L\AppData\Local")));
        assert!(!is_nebula_folder(Path::new(r"C:\Users\L\Documents")));
    }

    #[test]
    fn command_lists_every_path() {
        let cmd = build_command(&[PathBuf::from(r"C:\a"), PathBuf::from(r"C:\b c")]);
        assert!(cmd.contains(r"'C:\a','C:\b c'"));
    }
}
