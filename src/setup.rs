use std::{
    ffi::OsStr,
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

use serde_json::Value;

use crate::{dock, prefs, themes, userdata};

pub const HTML: &str = include_str!("setup.html");
const EXE_NAME: &str = "Nebula.exe";
const LINK_NAME: &str = "Nebula.lnk";
/// Set in `build.rs`, and the same in every release. The dev build has them too.
const PRODUCT: &str = "Nebula";
const DESCRIPTION: &str = "Nebula Discord Client";
/// Where setup last installed Nebula.
const DIR_KEY: &str = "install-dir";
const SELF_VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn default_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
}

fn legacy_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Programs")
        .join("Nebula")
}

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

/// The install folder to offer when setup runs again, as the page's choice and custom path.
/// A copy that setup did not install, such as a fresh download, offers the default folder.
pub fn current_location(data_dir: &Path) -> (&'static str, String) {
    let here = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf));
    let saved = userdata::get(data_dir, DIR_KEY).map(PathBuf::from);
    match (here, saved) {
        (Some(here), Some(saved)) if same_path(&here, &saved) => location_of(&saved),
        _ => ("default", String::new()),
    }
}

fn location_of(dir: &Path) -> (&'static str, String) {
    if same_path(dir, &default_dir()) {
        ("default", String::new())
    } else if same_path(dir, &documents_dir()) {
        ("documents", String::new())
    } else {
        ("custom", dir.display().to_string())
    }
}

/// The full path of a program in System32. A bare name would run a file of that name from
/// Nebula's own folder first, which is often the downloads folder.
pub fn system_exe(name: &str) -> PathBuf {
    std::env::var_os("SystemRoot")
        .map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from)
        .join("System32")
        .join(name)
}

pub fn is_done(data_dir: &Path) -> bool {
    userdata::get(data_dir, "setup-done").is_some()
}

fn mark_done(data_dir: &Path) -> io::Result<()> {
    userdata::set(data_dir, "setup-done", "yes")
}

pub fn reopen(data_dir: &Path) -> io::Result<()> {
    userdata::remove(data_dir, "setup-done")
}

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

pub fn parse_choices(
    text: &str,
    known_theme: impl Fn(&str) -> Option<&'static str>,
) -> Result<Choices, String> {
    let v: Value =
        serde_json::from_str(text).map_err(|_| "Setup sent bad settings.".to_string())?;
    let flag = |k: &str, default: bool| v.get(k).and_then(Value::as_bool).unwrap_or(default);
    let theme = v
        .get("theme")
        .and_then(Value::as_str)
        .and_then(known_theme)
        .ok_or("Unknown theme.")?;
    let dir = location(
        v.get("location")
            .and_then(Value::as_str)
            .unwrap_or("default"),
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

pub fn parse_version(text: &str) -> Option<Version> {
    let mut parts = text
        .trim()
        .trim_start_matches('v')
        .split('.')
        .map(|p| p.parse::<u64>().ok());
    Some((parts.next()??, parts.next()??, parts.next()??))
}

fn show_version(v: Version) -> String {
    format!("{}.{}.{}", v.0, v.1, v.2)
}

#[derive(Debug)]
pub struct Install {
    pub exe: PathBuf,
    version: Version,
    product: String,
    description: String,
}

#[derive(Debug)]
pub struct Link {
    pub path: PathBuf,
    pub target: PathBuf,
    description: String,
}

#[derive(Debug, Default)]
pub struct Scan {
    pub installs: Vec<Install>,
    pub links: Vec<Link>,
}

impl Install {
    fn is_nebula(&self) -> bool {
        self.product.trim() == PRODUCT && self.description.trim() == DESCRIPTION
    }

    /// Another program that is also called Nebula.exe. A damaged file has no details at all.
    fn is_other_app(&self) -> bool {
        !self.is_nebula() && !(self.product.is_empty() && self.description.is_empty())
    }
}

impl Link {
    /// Whether this is a shortcut every version of setup makes, not one made by hand.
    fn is_from_setup(&self) -> bool {
        self.description == PRODUCT
            && self
                .path
                .file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case(LINK_NAME))
    }
}

/// Whether the exe was built in a source folder, as a dev build is.
fn is_in_source_folder(exe: &Path) -> bool {
    exe.ancestors()
        .skip(1)
        .take(4)
        .any(|dir| dir.join("Cargo.toml").is_file())
}

impl Scan {
    /// Leaves only what setup may replace and the wipe may delete: Nebula itself, in a folder
    /// setup uses or where one of its own shortcuts leads, and the shortcuts to it.
    pub fn only_nebula(self, known_exes: &[PathBuf]) -> Self {
        let Self { installs, links } = self;
        let installs: Vec<Install> = installs
            .into_iter()
            .filter(|i| {
                i.is_nebula()
                    && !is_in_source_folder(&i.exe)
                    && (known_exes.iter().any(|known| same_path(known, &i.exe))
                        || links
                            .iter()
                            .any(|l| l.is_from_setup() && same_path(&l.target, &i.exe)))
            })
            .collect();
        let links = links
            .into_iter()
            .filter(|l| {
                installs.iter().any(|i| same_path(&i.exe, &l.target))
                    || (l.is_from_setup() && !l.target.exists())
            })
            .collect();
        Self { installs, links }
    }
}

fn same_path(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => a.as_os_str().eq_ignore_ascii_case(b.as_os_str()),
    }
}

/// Runs a hidden PowerShell script with the given environment and returns what it printed.
/// Values are passed through the environment, never pasted into the script.
#[cfg(target_os = "windows")]
fn run_powershell(script: &str, variables: &[(&str, &OsStr)]) -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    // Without this, folder names with accented letters come back garbled.
    let script = format!("[Console]::OutputEncoding = [Text.Encoding]::UTF8\n{script}");
    let output = Command::new(system_exe(r"WindowsPowerShell\v1.0\powershell.exe"))
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
        ])
        .args(["-Command", &script])
        .envs(variables.iter().copied())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("could not run PowerShell: {e}"))?;
    if !output.status.success() {
        return Err("PowerShell reported an error".into());
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .trim_start_matches('\u{feff}')
        .trim()
        .to_owned())
}

#[cfg(target_os = "windows")]
pub fn scan_installs(known_exes: &[PathBuf]) -> Result<Scan, String> {
    let script = r#"
$ws = New-Object -ComObject WScript.Shell
$links = @()
$roots = @(@([Environment]::GetFolderPath('Desktop'), $false), @([Environment]::GetFolderPath('Programs'), $true))
foreach ($r in $roots) {
  Get-ChildItem -LiteralPath $r[0] -Filter *.lnk -Recurse:$r[1] -ErrorAction SilentlyContinue | ForEach-Object {
    $s = $ws.CreateShortcut($_.FullName)
    $t = $s.TargetPath
    if ($t -and [IO.Path]::GetFileName($t) -ieq 'Nebula.exe') { $links += [pscustomobject]@{ path = $_.FullName; target = $t; description = $s.Description } }
  }
}
$exes = @(@($env:NEB_KNOWN -split "`n") + @($links | ForEach-Object { $_.target })) | Where-Object { $_ } | Sort-Object -Unique
$installs = @()
foreach ($e in $exes) {
  if (Test-Path -LiteralPath $e -PathType Leaf) { $v = (Get-Item -LiteralPath $e).VersionInfo; $installs += [pscustomobject]@{ exe = $e; version = $v.FileVersion; product = $v.ProductName; description = $v.FileDescription } }
}
[pscustomobject]@{ installs = @($installs); links = @($links) } | ConvertTo-Json -Depth 4 -Compress
"#;
    let known = known_exes
        .iter()
        .map(|p| p.display().to_string())
        .collect::<Vec<_>>()
        .join("\n");
    let text = run_powershell(script, &[("NEB_KNOWN", OsStr::new(&known))])
        .map_err(|e| format!("could not look for other Nebula installs: {e}"))?;
    let v: Value =
        serde_json::from_str(&text).map_err(|_| "could not read the install list".to_string())?;
    let text = |item: &Value, key: &str| item[key].as_str().unwrap_or_default().to_owned();
    let installs = v["installs"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|i| {
                    Some(Install {
                        exe: PathBuf::from(i["exe"].as_str()?),
                        version: parse_version(&text(i, "version")).unwrap_or_default(),
                        product: text(i, "product"),
                        description: text(i, "description"),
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
                        description: text(l, "description"),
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

pub fn install_exe(dir: &Path) -> Result<PathBuf, String> {
    let source = std::env::current_exe().map_err(|e| format!("could not find nebula.exe: {e}"))?;
    fs::create_dir_all(dir).map_err(|e| format!("could not create {}: {e}", dir.display()))?;
    let target = dir.join(EXE_NAME);
    if !same_path(&source, &target) {
        fs::copy(&source, &target).map_err(|e| format!("could not copy nebula.exe: {e}"))?;
    }
    Ok(target)
}

#[cfg(target_os = "windows")]
pub fn create_shortcuts(exe: &Path, desktop: bool, start_menu: bool) -> Result<(), String> {
    if !desktop && !start_menu {
        return Ok(());
    }
    let script = r#"
$ws = New-Object -ComObject WScript.Shell
$folders = @()
if ($env:NEB_DESKTOP -eq '1') { $folders += [Environment]::GetFolderPath('Desktop') }
if ($env:NEB_START -eq '1') { $folders += [Environment]::GetFolderPath('Programs') }
$failed = $false
foreach ($f in $folders) { try {
  $s = $ws.CreateShortcut((Join-Path $f 'Nebula.lnk'))
  $s.TargetPath = $env:NEB_EXE
  $s.WorkingDirectory = $env:NEB_DIR
  $s.IconLocation = $env:NEB_EXE + ',0'
  $s.Description = 'Nebula'
  $s.Save()
} catch { $failed = $true } }
if ($failed) { exit 1 }
"#;
    let folder = exe.parent().unwrap_or(Path::new(""));
    let flag = |is_on: bool| OsStr::new(if is_on { "1" } else { "0" });
    run_powershell(
        script,
        &[
            ("NEB_EXE", exe.as_os_str()),
            ("NEB_DIR", folder.as_os_str()),
            ("NEB_DESKTOP", flag(desktop)),
            ("NEB_START", flag(start_menu)),
        ],
    )
    .map(|_| ())
    .map_err(|e| format!("could not create the shortcuts: {e}"))
}

#[cfg(not(target_os = "windows"))]
pub fn create_shortcuts(_exe: &Path, _desktop: bool, _start_menu: bool) -> Result<(), String> {
    Ok(())
}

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

pub fn finish(choices: &Choices, data_dir: &Path) -> Result<PathBuf, String> {
    let me = std::env::current_exe().map_err(|e| format!("could not find nebula.exe: {e}"))?;
    let mut known = known_exes(&choices.dir.join(EXE_NAME));
    known.push(me.clone());
    let scan = scan_installs(&known)?;
    let target = choices.dir.join(EXE_NAME);
    if scan
        .installs
        .iter()
        .any(|i| i.is_other_app() && same_path(&i.exe, &target))
    {
        return Err(format!(
            "{} belongs to a different app. Choose another folder. Nothing was changed.",
            target.display()
        ));
    }
    let scan = scan.only_nebula(&known);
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
    for old in scan
        .installs
        .iter()
        .filter(|i| !same_path(&i.exe, &exe) && !same_path(&i.exe, &me))
    {
        remove_old_install(&old.exe);
    }

    let err = |e: io::Error| format!("could not save settings: {e}");
    fs::create_dir_all(data_dir).map_err(err)?;
    themes::save_theme(data_dir, &choices.theme).map_err(err)?;
    prefs::set_switch(data_dir, "glass", choices.glass).map_err(err)?;
    dock::save(data_dir, choices.sidebar).map_err(err)?;
    prefs::set_switch(data_dir, "throttle", choices.low_power).map_err(err)?;
    if choices.vencord {
        userdata::remove(data_dir, "no-vencord").map_err(err)?;
    } else {
        userdata::set(data_dir, "no-vencord", "yes").map_err(err)?;
    }
    userdata::set(data_dir, DIR_KEY, &choices.dir.display().to_string()).map_err(err)?;
    mark_done(data_dir).map_err(err)?;

    // Last, so that a shortcut Windows refuses does not leave setup unfinished.
    create_shortcuts(&exe, choices.desktop_shortcut, choices.start_menu).map_err(|e| {
        format!(
            "Nebula is installed in {}, but {e}. Try again, or untick a shortcut in Dev Tools.",
            choices.dir.display()
        )
    })?;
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
        let c = parse_choices(
            r#"{"theme":"rose","glass":true,"location":"default"}"#,
            theme,
        )
        .unwrap();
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
        let c = parse_choices(
            r#"{"theme":"nebula","desktopShortcut":false,"startMenu":false}"#,
            theme,
        )
        .unwrap();
        assert!(!c.desktop_shortcut);
        assert!(!c.start_menu);
    }

    #[test]
    fn rejects_unknown_theme_and_bad_custom_path() {
        assert!(parse_choices(r#"{"theme":"evil"}"#, theme).is_err());
        assert!(parse_choices(
            r#"{"theme":"nebula","location":"custom","customDir":"relative"}"#,
            theme
        )
        .is_err());
        assert!(parse_choices(
            r#"{"theme":"nebula","location":"custom","customDir":""}"#,
            theme
        )
        .is_err());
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

    fn install(exe: &Path, product: &str) -> Install {
        fs::create_dir_all(exe.parent().unwrap()).unwrap();
        fs::write(exe, "").unwrap();
        Install {
            exe: exe.to_path_buf(),
            version: (0, 1, 0),
            product: product.into(),
            description: if product == PRODUCT { DESCRIPTION } else { "" }.into(),
        }
    }

    fn link(name: &str, target: &Path, description: &str) -> Link {
        Link {
            path: PathBuf::from(r"C:\links").join(name),
            target: target.to_path_buf(),
            description: description.into(),
        }
    }

    #[test]
    fn only_real_installs_and_their_shortcuts_are_touched() {
        let root = std::env::temp_dir().join(format!("nebula-setup-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let exe = |folder: &str| root.join(folder).join(EXE_NAME);
        let (known, custom) = (exe("known"), exe("custom"));
        let (other, by_hand) = (exe("other"), exe("by-hand"));
        let dev = root.join(r"dev\target\release").join(EXE_NAME);
        let known_other = exe("known-other");
        let scan = Scan {
            installs: vec![
                install(&known, PRODUCT),
                install(&custom, PRODUCT),
                install(&other, "Nebula VPN"),
                install(&known_other, "Nebula VPN"),
                install(&by_hand, PRODUCT),
                install(&dev, PRODUCT),
            ],
            links: vec![
                link("Known copy.lnk", &known, ""),
                link(LINK_NAME, &custom, "Nebula"),
                link(LINK_NAME, &other, "Nebula"),
                link("By hand.lnk", &by_hand, ""),
                link(LINK_NAME, &dev, "Nebula"),
                link(LINK_NAME, &exe("gone"), "Nebula"),
            ],
        };
        fs::write(root.join(r"dev\Cargo.toml"), "").unwrap();

        let scan = scan.only_nebula(&[known.clone(), known_other]);
        let exes: Vec<_> = scan.installs.iter().map(|i| i.exe.clone()).collect();
        assert_eq!(exes, [known.clone(), custom.clone()]);
        let targets: Vec<_> = scan.links.iter().map(|l| l.target.clone()).collect();
        assert_eq!(targets, [known, custom, exe("gone")]);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_damaged_exe_is_not_another_app() {
        let mut found = Install {
            exe: PathBuf::new(),
            version: (0, 0, 0),
            product: String::new(),
            description: String::new(),
        };
        assert!(!found.is_other_app());
        found.product = "Nebula".into();
        assert!(found.is_other_app());
        found.description = DESCRIPTION.into();
        assert!(!found.is_other_app());
    }

    #[test]
    fn setup_offers_the_folder_it_installed_to() {
        assert_eq!(location_of(&default_dir()).0, "default");
        assert_eq!(location_of(&documents_dir()).0, "documents");
        let custom = r"D:\Games\Nebula";
        assert_eq!(location_of(Path::new(custom)), ("custom", custom.into()));
        // The test's own exe was not installed by setup.
        let dir = std::env::temp_dir().join(format!("nebula-location-{}", std::process::id()));
        userdata::set(&dir, DIR_KEY, custom).unwrap();
        assert_eq!(current_location(&dir).0, "default");
        let _ = fs::remove_dir_all(&dir);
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
