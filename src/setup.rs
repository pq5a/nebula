use std::{
    ffi::OsStr,
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use serde_json::Value;

use crate::{
    background, dock, instance,
    places::{self, Place},
    prefs, startup, themes, updater, userdata,
};

pub const HTML: &str = include_str!("setup.html");
const EXE_NAME: &str = "Nebula.exe";
const LINK_NAME: &str = "Nebula.lnk";
/// Set in `build.rs`, and the same in every release. The dev build has them too.
const PRODUCT: &str = "Nebula";
const DESCRIPTION: &str = "Nebula Discord Client";
/// Where setup last installed Nebula.
const DIR_KEY: &str = "install-dir";
const SELF_VERSION: &str = env!("CARGO_PKG_VERSION");
const POWERSHELL_TIMEOUT: Duration = Duration::from_secs(30);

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
    /// Settings as they are saved, by key.
    pub values: Vec<(&'static str, String)>,
    pub vencord: bool,
    pub startup: bool,
    /// The dock's switched-off cards. In this and the fields below, `None` keeps what is saved.
    pub hidden_widgets: Option<Vec<&'static str>>,
    /// Places by key. An inner `None` means automatic.
    pub places: Vec<(&'static str, Option<Place>)>,
    /// A picture as a data URL, or empty to remove the saved one.
    pub background: Option<String>,
    pub home_picture: Option<String>,
    /// The user's own pointer as it is saved, or empty to remove it.
    pub cursor_picture: Option<String>,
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

/// On-off settings: the page's name, the saved key, and whether a new user has it on.
const SWITCHES: [(&str, &str, bool); 9] = [
    ("glass", "glass", false),
    ("wallSides", "wall-sides", false),
    ("homeLogo", "home-logo", false),
    ("dock", "dock", false),
    ("performance", prefs::PERFORMANCE_KEY, false),
    ("throttle", "throttle", true),
    ("onTop", prefs::ON_TOP_KEY, false),
    ("closeToTray", prefs::CLOSE_TO_TRAY_KEY, false),
    ("badge", prefs::BADGE_KEY, true),
];

/// Reads the settings with more than two values. One the page left out keeps what is saved.
fn parse_values(v: &Value) -> Result<Vec<(&'static str, String)>, String> {
    type Check = fn(&str) -> Option<String>;
    let checks: [(&str, &'static str, Check); 9] = [
        ("font", prefs::FONT_KEY, |t| {
            prefs::is_font(t).then(|| t.to_owned())
        }),
        ("dockSide", dock::SIDE_KEY, |t| {
            dock::Side::parse(t).map(|side| side.id().to_owned())
        }),
        ("cursor", "cursor", |t| {
            prefs::known_cursor(t).map(str::to_owned)
        }),
        ("home", "home-color", |t| {
            prefs::known_home_color(t).map(str::to_owned)
        }),
        ("clockHours", prefs::CLOCK_HOURS_KEY, |t| {
            prefs::known_clock_hours(t).map(str::to_owned)
        }),
        ("tempUnit", prefs::TEMP_UNIT_KEY, |t| {
            prefs::known_temp_unit(t).map(str::to_owned)
        }),
        ("zoom", prefs::ZOOM_KEY, |t| {
            prefs::parse_zoom(t).map(|zoom| zoom.to_string())
        }),
        ("blur", background::BLUR_KEY, |t| {
            background::parse_blur(t).map(|blur| blur.to_string())
        }),
        ("glassLook", prefs::GLASS_LOOK_KEY, |t| {
            prefs::parse_glass_look(t).map(|look| look.map(|n| n.to_string()).join(","))
        }),
    ];
    let mut values = Vec::new();
    for (name, key, check) in checks {
        if let Some(text) = v.get(name).and_then(Value::as_str) {
            let value = check(text).ok_or_else(|| format!("Unknown setting for {name}."))?;
            values.push((key, value));
        }
    }
    Ok(values)
}

fn parse_places(v: &Value) -> Result<Vec<(&'static str, Option<Place>)>, String> {
    let mut chosen = Vec::new();
    for (name, key) in [
        ("weatherPlace", places::WEATHER_KEY),
        ("clockPlace", places::CLOCK_KEY),
    ] {
        match v.get(name) {
            None => {}
            Some(Value::Null) => chosen.push((key, None)),
            Some(place) => {
                let place = Place::parse(&place.to_string()).ok_or("Unknown location.")?;
                chosen.push((key, Some(place)));
            }
        }
    }
    Ok(chosen)
}

/// Reads a picture the page encoded. Empty means it was removed.
fn parse_picture(
    v: &Value,
    name: &str,
    is_picture: impl Fn(&str) -> bool,
) -> Result<Option<String>, String> {
    match v.get(name).and_then(Value::as_str) {
        Some(picture) if !picture.is_empty() && !is_picture(picture) => {
            Err("That picture could not be used. Choose another one.".into())
        }
        picture => Ok(picture.map(str::to_owned)),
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
    let mut values = parse_values(&v)?;
    values.extend(SWITCHES.map(|(name, key, default)| {
        let value = if flag(name, default) { "on" } else { "off" };
        (key, value.to_owned())
    }));
    let hidden_widgets = v
        .get("hiddenWidgets")
        .and_then(Value::as_str)
        .map(|list| dock::parse_hidden(list).ok_or("Unknown widget."))
        .transpose()?;
    Ok(Choices {
        theme: theme.to_string(),
        values,
        vencord: flag("vencord", true),
        startup: flag("startup", false),
        hidden_widgets,
        places: parse_places(&v)?,
        background: parse_picture(&v, "background", background::is_image)?,
        home_picture: parse_picture(&v, "homePicture", prefs::is_home_picture)?,
        cursor_picture: parse_picture(&v, "cursorPicture", prefs::is_cursor_picture)?,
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

pub fn same_path(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => a.as_os_str().eq_ignore_ascii_case(b.as_os_str()),
    }
}

/// Runs the command and returns what it printed, giving up and killing it after `timeout`,
/// so a blocked or hung program cannot leave setup waiting forever.
fn run_within(mut command: Command, timeout: Duration) -> Result<String, String> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("could not run PowerShell: {e}"))?;
    let mut pipe = child.stdout.take().ok_or("PowerShell has no output")?;
    let (sender, output) = mpsc::channel();
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = pipe.read_to_end(&mut bytes);
        let _ = sender.send(bytes);
    });

    let deadline = Instant::now() + timeout;
    let too_slow = || "PowerShell took too long to answer".to_string();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(20)),
            result => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(result.map_or_else(|e| e.to_string(), |_| too_slow()));
            }
        }
    };
    if !status.success() {
        return Err("PowerShell reported an error".into());
    }
    // A program it started may still hold the output open.
    let left = deadline.saturating_duration_since(Instant::now());
    let bytes = output
        .recv_timeout(left.max(Duration::from_secs(1)))
        .map_err(|_| too_slow())?;
    Ok(String::from_utf8_lossy(&bytes)
        .trim_start_matches('\u{feff}')
        .trim()
        .to_owned())
}

/// Runs a hidden PowerShell script with the given environment and returns what it printed.
/// Values are passed through the environment, never pasted into the script.
#[cfg(target_os = "windows")]
fn run_powershell(script: &str, variables: &[(&str, &OsStr)]) -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    // Without this, folder names with accented letters come back garbled.
    let script = format!("[Console]::OutputEncoding = [Text.Encoding]::UTF8\n{script}");
    let mut command = Command::new(system_exe(r"WindowsPowerShell\v1.0\powershell.exe"));
    command
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
        ])
        .args(["-Command", &script])
        .envs(variables.iter().copied())
        .creation_flags(CREATE_NO_WINDOW);
    run_within(command, POWERSHELL_TIMEOUT)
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

/// Whether installing would replace an exe that differs from the one running setup.
fn would_overwrite(source: &Path, target: &Path) -> bool {
    target.exists()
        && !same_path(source, target)
        && !matches!((fs::read(source), fs::read(target)), (Ok(a), Ok(b)) if a == b)
}

/// Windows does not let a running program be opened for writing.
fn is_running(exe: &Path) -> bool {
    const ERROR_SHARING_VIOLATION: i32 = 32;
    fs::OpenOptions::new()
        .write(true)
        .open(exe)
        .is_err_and(|e| e.raw_os_error() == Some(ERROR_SHARING_VIOLATION))
}

pub fn install_exe(dir: &Path) -> Result<PathBuf, String> {
    let source = std::env::current_exe().map_err(|e| format!("could not find nebula.exe: {e}"))?;
    install_from(&source, dir)
}

fn install_from(source: &Path, dir: &Path) -> Result<PathBuf, String> {
    fs::create_dir_all(dir).map_err(|e| format!("could not create {}: {e}", dir.display()))?;
    let target = dir.join(EXE_NAME);
    // Nothing to write if this very version is already there.
    if same_path(source, &target) || (target.exists() && !would_overwrite(source, &target)) {
        return Ok(target);
    }
    if is_running(&target) {
        return Err(format!(
            "Nebula is running from {}. Close Nebula first, then try again.",
            dir.display()
        ));
    }
    let bytes = fs::read(source).map_err(|e| format!("could not read nebula.exe: {e}"))?;
    updater::replace_exe(&target, &bytes, &updater::sha256_hex(&bytes))
        .map_err(|e| format!("could not install nebula.exe: {e}"))?;
    Ok(target)
}

/// Without a list of installs nothing may be deleted, and no other exe overwritten.
fn scan_or_nothing(
    scan: Result<Scan, String>,
    source: &Path,
    target: &Path,
) -> Result<Scan, String> {
    scan.or_else(|e| {
        if would_overwrite(source, target) {
            return Err(format!(
                "{e}, so {} was not overwritten. Choose another folder. Nothing was changed.",
                target.display()
            ));
        }
        eprintln!("{e}");
        Ok(Scan::default())
    })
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
        let _ = fs::remove_file(dir.join(updater::OLD_NAME));
        let _ = fs::remove_file(dir.join(updater::NEW_NAME));
        let _ = fs::remove_dir(dir);
    }
}

/// Starts the copy that takes this one's place. It waits for this one to close.
pub fn launch(exe: &Path) -> Result<(), String> {
    start(exe, instance::RESTART_VARIABLE)
}

/// Opens another window beside this one.
pub fn open_window() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("could not find nebula.exe: {e}"))?;
    start(&exe, instance::NEW_WINDOW_VARIABLE)
}

/// `variable` tells the new copy why it was started.
fn start(exe: &Path, variable: &str) -> Result<(), String> {
    let mut command = Command::new(exe);
    command.env(variable, "1");
    if let Some(dir) = exe.parent() {
        command.current_dir(dir);
    }
    command
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("could not start {}: {e}", exe.display()))
}

fn save_settings(choices: &Choices, data_dir: &Path) -> Result<(), String> {
    let err = |e: io::Error| format!("could not save settings: {e}");
    fs::create_dir_all(data_dir).map_err(err)?;
    match choices.background.as_deref() {
        None => {}
        Some("") => background::remove(data_dir).map_err(err)?,
        Some(picture) => background::save(data_dir, picture)?,
    }
    if let Some(picture) = &choices.home_picture {
        prefs::save_home_picture(data_dir, picture).map_err(err)?;
    }
    // Saved before the chosen cursor, as it also switches to the picture.
    if let Some(picture) = &choices.cursor_picture {
        prefs::save_cursor_picture(data_dir, picture).map_err(err)?;
    }
    themes::save_theme(data_dir, &choices.theme).map_err(err)?;
    for (key, value) in &choices.values {
        userdata::set(data_dir, key, value).map_err(err)?;
    }
    if let Some(hidden) = &choices.hidden_widgets {
        dock::save_hidden(data_dir, hidden).map_err(err)?;
    }
    for (key, place) in &choices.places {
        places::save(data_dir, key, place.as_ref()).map_err(err)?;
    }
    if choices.vencord {
        userdata::remove(data_dir, "no-vencord").map_err(err)?;
    } else {
        userdata::set(data_dir, "no-vencord", "yes").map_err(err)?;
    }
    userdata::set(data_dir, DIR_KEY, &choices.dir.display().to_string()).map_err(err)?;
    mark_done(data_dir).map_err(err)
}

pub fn finish(choices: &Choices, data_dir: &Path) -> Result<PathBuf, String> {
    let me = std::env::current_exe().map_err(|e| format!("could not find nebula.exe: {e}"))?;
    let mut known = known_exes(&choices.dir.join(EXE_NAME));
    known.push(me.clone());
    let target = choices.dir.join(EXE_NAME);
    let scan = scan_or_nothing(scan_installs(&known), &me, &target)?;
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

    save_settings(choices, data_dir)?;

    // Last, so that something Windows refuses does not leave setup unfinished.
    startup::set_for(choices.startup.then_some(exe.as_path())).map_err(|e| {
        format!(
            "Nebula is installed in {}, but Start with Windows could not be changed: {e}. Try again, or change that switch under Window.",
            choices.dir.display()
        )
    })?;
    create_shortcuts(&exe, choices.desktop_shortcut, choices.start_menu).map_err(|e| {
        format!(
            "Nebula is installed in {}, but {e}. Try again, or untick a shortcut in Install options.",
            choices.dir.display()
        )
    })?;
    Ok(exe)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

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
        let value = |key: &str| {
            let found = c.values.iter().find(|(k, _)| *k == key);
            found.map(|(_, value)| value.as_str())
        };
        assert_eq!(value("glass"), Some("on"));
        assert_eq!(value("dock"), Some("off"));
        assert_eq!(value("throttle"), Some("on"));
        assert_eq!(value("badge"), Some("on"));
        // Left out by the page, so what is saved stays.
        assert_eq!(value("cursor"), None);
        assert_eq!((&c.background, &c.hidden_widgets), (&None, &None));
        assert!(c.vencord);
        assert!(!c.startup);
        assert!(c.desktop_shortcut);
        assert!(c.start_menu);
    }

    #[test]
    fn every_choice_is_saved_where_nebula_reads_it() {
        let dir = std::env::temp_dir().join(format!("nebula-setup-save-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let c = parse_choices(
            r##"{"theme":"rose","glass":true,"wallSides":true,"homeLogo":true,"dock":true,
            "performance":false,"throttle":false,"onTop":true,"closeToTray":true,"badge":false,
            "cursor":"ring","cursorPicture":"0,0;data:image/webp;base64,UklGRg==",
            "font":"own:Papyrus","dockSide":"left","home":"teal","clockHours":"24","tempUnit":"f","zoom":"120",
            "blur":"12","glassLook":"10,80,150,0","hiddenWidgets":"lookup,timer",
            "weatherPlace":{"name":"Leeds","region":"England","country":"UK","latitude":53.8,"longitude":-1.5,"timezone":"Europe/London"},
            "clockPlace":null,"vencord":false,
            "background":"data:image/webp;base64,UklGRg==","homePicture":"data:image/webp;base64,UklGRg=="}"##,
            theme,
        )
        .unwrap();
        save_settings(&c, &dir).unwrap();
        let settings = prefs::page_settings(&dir, dock::is_wanted(&dir));
        for (key, value) in [
            ("theme", json!("rose")),
            ("glass", json!(true)),
            ("wallSides", json!(true)),
            ("homeLogo", json!(true)),
            ("dock", json!(true)),
            ("performance", json!(false)),
            ("throttle", json!(false)),
            ("onTop", json!(true)),
            ("closeToTray", json!(true)),
            ("badge", json!(false)),
            ("cursor", json!("ring")),
            (
                "cursorPicture",
                json!("0,0;data:image/webp;base64,UklGRg=="),
            ),
            ("font", json!("own:Papyrus")),
            ("dockSide", json!("left")),
            ("home", json!("teal")),
            ("clockHours", json!("24")),
            ("tempUnit", json!("f")),
            ("zoom", json!(120)),
            ("blur", json!(12)),
            ("glassLook", json!([10, 80, 150, 0])),
            ("hiddenWidgets", json!(["lookup", "timer"])),
            ("clockPlace", json!(null)),
            ("homePicture", json!("data:image/webp;base64,UklGRg==")),
        ] {
            assert_eq!(settings[key], value, "{key}");
        }
        assert_eq!(settings["weatherPlace"]["name"], "Leeds");
        assert!(background::exists(&dir) && !prefs::vencord(&dir) && is_done(&dir));

        // Setup run again without touching the pictures keeps them, and removing them works.
        let again = parse_choices(r#"{"theme":"nebula"}"#, theme).unwrap();
        save_settings(&again, &dir).unwrap();
        assert!(background::exists(&dir) && prefs::vencord(&dir));
        assert_eq!(prefs::cursor(&dir), "ring");
        assert_eq!(prefs::font(&dir), "own:Papyrus");
        assert!(prefs::cursor_picture(&dir).is_some());
        let text = r#"{"theme":"nebula","cursor":"own"}"#;
        save_settings(&parse_choices(text, theme).unwrap(), &dir).unwrap();
        assert_eq!(prefs::cursor(&dir), "own");
        let text = r#"{"theme":"nebula","background":"","homePicture":"","cursorPicture":""}"#;
        save_settings(&parse_choices(text, theme).unwrap(), &dir).unwrap();
        assert!(!background::exists(&dir));
        assert_eq!(userdata::get(&dir, prefs::HOME_PICTURE_KEY), None);
        assert_eq!(prefs::cursor_picture(&dir), None);
        assert_eq!(prefs::cursor(&dir), "system");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn unknown_values_are_rejected() {
        for extra in [
            r#""cursor":"../evil""#,
            r#""cursorPicture":"0,0;nonsense""#,
            r#""font":"own:a;b""#,
            r#""dockSide":"top""#,
            r##""home":"#ff0000""##,
            r#""zoom":"900""#,
            r#""glassLook":"1,2""#,
            r#""hiddenWidgets":"evil""#,
            r#""weatherPlace":{"name":"x"}"#,
            r#""background":"https://example.com/a.png""#,
            r#""homePicture":"nonsense""#,
        ] {
            let text = format!(r#"{{"theme":"nebula",{extra}}}"#);
            assert!(parse_choices(&text, theme).is_err(), "{extra}");
        }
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

    /// A fresh folder for one test.
    fn scratch(test: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nebula-inst-{}-{test}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn installing_replaces_the_exe_and_keeps_the_previous_one() {
        let root = scratch("replace");
        let (source, dir) = (root.join("setup.exe"), root.join("app"));
        fs::write(&source, "new").unwrap();
        let target = install_from(&source, &dir).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"new");
        assert!(!dir.join(updater::OLD_NAME).exists());
        fs::write(&target, "previous").unwrap();
        install_from(&source, &dir).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"new");
        assert_eq!(fs::read(dir.join(updater::OLD_NAME)).unwrap(), b"previous");
        assert!(!dir.join(updater::NEW_NAME).exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(windows)]
    #[test]
    fn a_running_target_is_not_replaced() {
        let root = scratch("running");
        let (source, target) = (root.join("setup.exe"), root.join(EXE_NAME));
        fs::write(&source, "new").unwrap();
        fs::copy(system_exe("ping.exe"), &target).unwrap();
        let mut child = Command::new(&target)
            .args(["-n", "30", "127.0.0.1"])
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let result = install_from(&source, &root);
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(result.unwrap_err().contains("Close Nebula first"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn without_a_scan_only_an_empty_or_identical_target_is_accepted() {
        let root = scratch("noscan");
        let (source, target) = (root.join("setup.exe"), root.join(EXE_NAME));
        fs::write(&source, "new").unwrap();
        let failed = || Err("blocked".to_string());
        assert!(scan_or_nothing(failed(), &source, &target)
            .unwrap()
            .installs
            .is_empty());
        fs::write(&target, "new").unwrap();
        assert!(scan_or_nothing(failed(), &source, &target).is_ok());
        fs::write(&target, "other").unwrap();
        assert!(scan_or_nothing(failed(), &source, &target).is_err());
        assert!(scan_or_nothing(failed(), &target, &target).is_ok());
        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(windows)]
    #[test]
    fn a_hung_program_is_stopped() {
        let mut command = Command::new(system_exe("ping.exe"));
        command.args(["-n", "30", "127.0.0.1"]);
        let started = Instant::now();
        let error = run_within(command, Duration::from_millis(500)).unwrap_err();
        assert!(error.contains("too long"));
        assert!(started.elapsed() < Duration::from_secs(10));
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

    #[test]
    fn installing_the_same_version_again_keeps_the_previous_one() {
        let root = scratch("same");
        let (source, target) = (root.join("setup.exe"), root.join(EXE_NAME));
        fs::write(&source, "new").unwrap();
        fs::write(&target, "new").unwrap();
        fs::write(root.join(updater::OLD_NAME), "previous").unwrap();
        for from in [&source, &target] {
            assert_eq!(install_from(from, &root).unwrap(), target);
        }
        assert_eq!(fs::read(root.join(updater::OLD_NAME)).unwrap(), b"previous");
        assert!(!root.join(updater::NEW_NAME).exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(windows)]
    #[test]
    fn a_programs_answer_is_trimmed_and_its_failure_is_an_error() {
        let run = |line: &str| {
            let mut command = Command::new(system_exe("cmd.exe"));
            command.args(["/d", "/c", line]);
            run_within(command, Duration::from_secs(10))
        };
        assert_eq!(run("echo  found ").as_deref(), Ok("found"));
        assert!(run("exit 3").unwrap_err().contains("reported an error"));
    }
}
