use std::{
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

use serde_json::Value;

use crate::{
    background, dock, elevation, instance,
    places::{self, Place},
    prefs,
    shortcuts::{self, Details, Folders},
    startup, themes,
    updater::{self, Version},
    userdata,
};

pub const HTML: &str = include_str!("setup.html");
const EXE_NAME: &str = "Nebula.exe";
/// What setup calls its shortcuts. The second is for when another app has the first.
const LINK_NAMES: [&str; 2] = ["Nebula.lnk", "Nebula Discord.lnk"];
/// Set in `build.rs`, and the same in every release. The dev build has them too.
const PRODUCT: &str = "Nebula";
const DESCRIPTION: &str = "Nebula Discord Client";
/// Where setup last installed Nebula.
const DIR_KEY: &str = "install-dir";
/// The copy setup moved Nebula from. It ran setup, so it could not be deleted then.
const MOVED_KEY: &str = "moved-from";

pub fn current_exe() -> Result<PathBuf, String> {
    std::env::current_exe().map_err(|e| format!("could not find nebula.exe: {e}"))
}

pub fn default_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
}

/// Where early versions of setup put Nebula.
pub fn legacy_dir() -> PathBuf {
    default_dir().join("Programs").join("Nebula")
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

/// Whether this is the copy setup installed, not one that was just downloaded.
pub fn is_installed(data_dir: &Path) -> bool {
    let exe = std::env::current_exe().unwrap_or_default();
    userdata::get(data_dir, DIR_KEY).is_some_and(|dir| {
        exe.parent()
            .is_some_and(|here| same_path(here, Path::new(&dir)))
    })
}

/// Whether to offer a desktop and a Start menu shortcut. When setup runs again, those are the
/// ones that are there now.
pub fn current_shortcuts(data_dir: &Path) -> (bool, bool) {
    if !is_installed(data_dir) {
        return (true, true);
    }
    let Ok(exe) = std::env::current_exe() else {
        return (true, true);
    };
    let folders = Folders::of_user();
    // Somewhere unknown, it is offered as if for the first time.
    let is_in = |folder: &Option<PathBuf>| {
        let Some(dir) = folder else { return true };
        !own_links(dir, &exe).is_empty()
    };
    (is_in(&folders.desktop), is_in(&folders.programs))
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

/// Whether setup was finished. If the settings are there but cannot be read, it was.
pub fn is_done(data_dir: &Path) -> bool {
    userdata::try_get(data_dir, "setup-done").map_or(true, |done| done.is_some())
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
    fn new(exe: PathBuf, details: Details) -> Self {
        Self {
            exe,
            version: updater::parse_file_version(&details.version).unwrap_or_default(),
            product: details.product,
            description: details.description,
        }
    }

    fn read(exe: &Path) -> Self {
        Self::new(exe.to_path_buf(), shortcuts::details(exe))
    }

    fn is_nebula(&self) -> bool {
        self.product.trim() == PRODUCT && self.description.trim() == DESCRIPTION
    }

    /// Another program that is also called Nebula.exe. A damaged file has no details at all.
    fn is_other_app(&self) -> bool {
        !self.is_nebula() && !(self.product.is_empty() && self.description.is_empty())
    }
}

/// Whether the file is some version of Nebula, by what it says about itself.
pub fn is_nebula(exe: &Path) -> bool {
    Install::read(exe).is_nebula()
}

fn is_named(path: &Path, name: &str) -> bool {
    path.file_name()
        .is_some_and(|own| own.eq_ignore_ascii_case(name))
}

/// Only a folder with this name may ever be deleted, and only once it is empty.
pub fn is_nebula_dir(dir: &Path) -> bool {
    is_named(dir, "Nebula")
}

/// Whether the drive or network folder that `path` is on can be reached at all.
fn is_drive_there(path: &Path) -> bool {
    path.ancestors().last().is_some_and(Path::exists)
}

impl Link {
    fn read(path: PathBuf) -> Option<Self> {
        let (target, description) = shortcuts::read(&path).ok()?;
        Some(Self {
            path,
            target,
            description,
        })
    }

    /// Whether this is a shortcut every version of setup makes, not one made by hand.
    fn is_from_setup(&self) -> bool {
        self.description == PRODUCT && LINK_NAMES.iter().any(|name| is_named(&self.path, name))
    }

    /// Whether setup may write a new shortcut over this one.
    fn is_ours(&self) -> bool {
        let target = Install::read(&self.target);
        is_named(&self.target, EXE_NAME)
            && !target.is_other_app()
            && (target.is_nebula() || self.description == PRODUCT)
    }

    /// A shortcut of setup's that leads nowhere. One to a drive that is not plugged in may work
    /// again later.
    fn is_dead(&self) -> bool {
        self.is_from_setup() && is_drive_there(&self.target) && !self.target.exists()
    }
}

/// Whether the exe was built in a source folder, as a dev build is.
pub fn is_in_source_folder(exe: &Path) -> bool {
    exe.ancestors()
        .skip(1)
        .take(4)
        .any(|dir| dir.join("Cargo.toml").is_file())
}

impl Scan {
    /// Whether setup put Nebula there, as far as can be told: it is in a folder setup uses, or
    /// one of setup's own shortcuts leads to it.
    fn is_installed(&self, install: &Install, known_exes: &[PathBuf]) -> bool {
        install.is_nebula()
            && !is_in_source_folder(&install.exe)
            && (known_exes
                .iter()
                .any(|known| same_path(known, &install.exe))
                || self
                    .links
                    .iter()
                    .any(|l| l.is_from_setup() && same_path(&l.target, &install.exe)))
    }

    /// Leaves only what setup may replace and the wipe may delete: Nebula itself, in a folder
    /// setup uses or where one of its own shortcuts leads, and the shortcuts to it.
    pub fn only_nebula(mut self, known_exes: &[PathBuf]) -> Self {
        let installs = std::mem::take(&mut self.installs)
            .into_iter()
            .filter(|i| self.is_installed(i, known_exes))
            .collect::<Vec<_>>();
        let links = self
            .links
            .into_iter()
            .filter(|l| installs.iter().any(|i| same_path(&i.exe, &l.target)) || l.is_dead())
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

/// Finds every shortcut that leads to a Nebula.exe, and every Nebula.exe among `known_exes` and
/// where the shortcuts lead. Other apps with that name are in the list too.
pub fn scan_installs(known_exes: &[PathBuf], folders: &Folders) -> Result<Scan, String> {
    shortcuts::can_read().map_err(|e| format!("could not look for other Nebula installs: {e}"))?;
    let links: Vec<Link> = folders
        .link_files()
        .into_iter()
        .filter_map(Link::read)
        .filter(|link| is_named(&link.target, EXE_NAME))
        .collect();
    let mut installs: Vec<Install> = Vec::new();
    for exe in known_exes.iter().chain(links.iter().map(|l| &l.target)) {
        if exe.is_file() && !installs.iter().any(|i| same_path(&i.exe, exe)) {
            installs.push(Install::read(exe));
        }
    }
    Ok(Scan { installs, links })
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
    updater::replace_exe(&target, &bytes)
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

/// The name setup may use for its shortcut in `dir`. Another app's shortcut stays as it is.
fn free_link(dir: &Path) -> Result<PathBuf, String> {
    LINK_NAMES
        .iter()
        .map(|name| dir.join(name))
        .find(|path| !path.exists() || Link::read(path.clone()).is_some_and(|link| link.is_ours()))
        .ok_or_else(|| {
            format!(
                "other apps have the names it would use in {}",
                dir.display()
            )
        })
}

/// Makes the chosen shortcuts, and removes the ones setup made before where the box is off.
fn sync_shortcuts(
    exe: &Path,
    folders: &Folders,
    desktop: bool,
    start_menu: bool,
) -> Result<(), String> {
    let mut result = Ok(());
    for (dir, is_wanted) in [(&folders.desktop, desktop), (&folders.programs, start_menu)] {
        let done = match dir {
            Some(dir) if is_wanted => {
                free_link(dir).and_then(|path| shortcuts::create(&path, exe, PRODUCT))
            }
            Some(dir) => {
                remove_own_links(dir, exe);
                Ok(())
            }
            None if is_wanted => Err("Windows did not say where they belong".into()),
            None => Ok(()),
        };
        // One that fails does not stop the other.
        result = result.and(done);
    }
    result.map_err(|e| format!("could not create the shortcuts: {e}"))
}

/// Removes setup's own shortcuts to `exe` that are directly in `dir`.
fn remove_own_links(dir: &Path, exe: &Path) {
    for link in own_links(dir, exe) {
        remove_link(&link.path);
    }
}

/// Setup's own shortcuts to `exe` that are directly in `dir`.
fn own_links(dir: &Path, exe: &Path) -> Vec<Link> {
    LINK_NAMES
        .iter()
        .filter_map(|name| Link::read(dir.join(name)))
        .filter(|link| link.is_from_setup() && same_path(&link.target, exe))
        .collect()
}

fn remove_link(path: &Path) {
    if let Err(e) = fs::remove_file(path) {
        eprintln!("could not remove shortcut {}: {e}", path.display());
    }
}

fn remove_old_install(exe: &Path) -> bool {
    if let Err(e) = fs::remove_file(exe) {
        eprintln!("could not remove old Nebula at {}: {e}", exe.display());
        return false;
    }
    if let Some(dir) = exe.parent() {
        let _ = fs::remove_file(dir.join(updater::OLD_NAME));
        let _ = fs::remove_file(dir.join(updater::NEW_NAME));
        if is_nebula_dir(dir) {
            // Only works if nothing else is in it.
            let _ = fs::remove_dir(dir);
        }
    }
    true
}

/// Deletes the copy setup moved Nebula from, now that it has closed. `keep_trying` calls what it
/// is given until that returns `true` or it has waited long enough.
pub fn remove_moved(data_dir: &Path, keep_trying: impl Fn(&mut dyn FnMut() -> bool) -> bool) {
    let Ok(me) = current_exe() else {
        return;
    };
    remove_moved_for(&me, data_dir, is_nebula, keep_trying);
}

fn remove_moved_for(
    me: &Path,
    data_dir: &Path,
    is_nebula: impl Fn(&Path) -> bool,
    keep_trying: impl Fn(&mut dyn FnMut() -> bool) -> bool,
) {
    let Some(old) = userdata::get(data_dir, MOVED_KEY).map(PathBuf::from) else {
        return;
    };
    // The note is only text in a file, so what it names is checked again.
    let may_go = old.is_absolute()
        && is_named(&old, EXE_NAME)
        && !same_path(&old, me)
        && !is_in_source_folder(&old)
        && is_nebula(&old);
    // Left for the next launch if it is still in use.
    if !may_go || keep_trying(&mut || remove_old_install(&old)) {
        if let Err(e) = userdata::remove(data_dir, MOVED_KEY) {
            eprintln!("could not forget the old Nebula: {e}");
        }
    }
}

/// Starts the copy that takes this one's place. It waits for this one to close.
pub fn launch(exe: &Path) -> Result<(), String> {
    start(exe, instance::RESTART_VARIABLE)
}

/// `launch` for the copy setup installed. Setup may need to run as administrator, but a program
/// that shows web pages must not.
pub fn open_installed(exe: &Path) -> Result<(), String> {
    if elevation::is_elevated() && elevation::start_without(exe, instance::RESTART_VARIABLE) {
        return Ok(());
    }
    launch(exe)
}

/// Opens another window beside this one.
pub fn open_window() -> Result<(), String> {
    start(&current_exe()?, instance::NEW_WINDOW_VARIABLE)
}

/// Runs `exe` in the folder it is in.
pub fn command_in_its_folder(exe: &Path) -> Command {
    let mut command = Command::new(exe);
    if let Some(dir) = exe.parent() {
        command.current_dir(dir);
    }
    command
}

/// `variable` tells the new copy why it was started.
fn start(exe: &Path, variable: &str) -> Result<(), String> {
    command_in_its_folder(exe)
        .env(variable, "1")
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
    let me = current_exe()?;
    let target = choices.dir.join(EXE_NAME);
    let folders = Folders::of_user();
    let mut known = known_exes(&target);
    known.push(me.clone());
    let scan = scan_installs(&known, &folders);
    let exe = move_in(choices, data_dir, &me, scan, &folders)?;

    // Last, so that something Windows refuses does not leave setup unfinished.
    startup::set_for(choices.startup.then_some(exe.as_path())).map_err(|e| {
        format!(
            "Nebula is installed in {}, but Start with Windows could not be changed: {e}. Try again, or change that switch under Window.",
            choices.dir.display()
        )
    })?;
    sync_shortcuts(&exe, &folders, choices.desktop_shortcut, choices.start_menu).map_err(|e| {
        format!(
            "Nebula is installed in {}, but {e}. Try again, or untick a shortcut below.",
            choices.dir.display()
        )
    })?;
    Ok(exe)
}

/// Refuses to replace another app, or a newer Nebula.
fn check_scan(scan: &Scan, me: &Path, target: &Path, known: &[PathBuf]) -> Result<(), String> {
    if scan
        .installs
        .iter()
        .any(|i| i.is_other_app() && same_path(&i.exe, target))
    {
        return Err(format!(
            "{} belongs to a different app. Choose another folder. Nothing was changed.",
            target.display()
        ));
    }
    let mine = updater::parse_version(updater::CURRENT_VERSION).unwrap_or_default();
    let newer = scan
        .installs
        .iter()
        .filter(|i| scan.is_installed(i, known) && !same_path(&i.exe, me) && i.version > mine)
        .max_by_key(|i| i.version);
    if let Some(newer) = newer {
        let dir = newer.exe.parent().unwrap_or(Path::new("")).display();
        return Err(format!(
            "A newer Nebula ({}) is already installed in {dir}. Use that one instead. Nothing was changed.",
            show_version(newer.version)
        ));
    }
    Ok(())
}

/// Puts `me`, the copy that runs setup, in the chosen folder, clears away older installs and
/// saves the settings.
fn move_in(
    choices: &Choices,
    data_dir: &Path,
    me: &Path,
    scan: Result<Scan, String>,
    folders: &Folders,
) -> Result<PathBuf, String> {
    let target = choices.dir.join(EXE_NAME);
    let scan = scan_or_nothing(scan, me, &target)?;
    // A fresh download is where the user put it, and stays there.
    let mut installed = known_exes(&target);
    installed.extend(userdata::get(data_dir, DIR_KEY).map(|dir| Path::new(&dir).join(EXE_NAME)));
    let must_leave_me = !same_path(me, &target)
        && scan
            .installs
            .iter()
            .any(|i| same_path(&i.exe, me) && scan.is_installed(i, &installed));
    let mut known = known_exes(&target);
    known.push(me.to_path_buf());
    check_scan(&scan, me, &target, &known)?;
    let scan = scan.only_nebula(&known);

    let exe = {
        let _lock = updater::lock(data_dir)?;
        install_from(me, &choices.dir)?
    };
    for link in scan.links.iter().filter(|l| !same_path(&l.target, &exe)) {
        let is_pinned = folders.taskbar.as_deref() == link.path.parent();
        // A pin is the user's own, so it stays and leads to the new place.
        if !is_pinned {
            remove_link(&link.path);
        } else if let Err(e) = shortcuts::repoint(&link.path, &exe) {
            eprintln!("could not change pin {}: {e}", link.path.display());
        }
    }
    for old in scan
        .installs
        .iter()
        .filter(|i| !same_path(&i.exe, &exe) && !same_path(&i.exe, me))
    {
        remove_old_install(&old.exe);
    }

    save_settings(choices, data_dir)?;
    if must_leave_me {
        if let Err(e) = userdata::set(data_dir, MOVED_KEY, &me.display().to_string()) {
            eprintln!("could not note the old Nebula: {e}");
        }
    }
    Ok(exe)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn theme(id: &str) -> Option<&'static str> {
        ["nebula", "rose"].into_iter().find(|t| *t == id)
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn the_shortcut_folders_are_found() {
        let folders = Folders::of_user();
        for folder in [folders.desktop, folders.programs] {
            assert!(folder.unwrap().is_absolute());
        }
        // Never installed, so both are offered.
        let dir = std::env::temp_dir().join("nebula-setup-none");
        assert!(!is_installed(&dir));
        assert_eq!(current_shortcuts(&dir), (true, true));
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

    /// A Nebula.exe of its own version, which the file itself does not hold.
    fn install(exe: &Path, product: &str) -> Install {
        fs::create_dir_all(exe.parent().unwrap()).unwrap();
        fs::write(exe, "old").unwrap();
        let details = Details {
            version: "0.1.0".into(),
            product: product.into(),
            description: if product == PRODUCT { DESCRIPTION } else { "" }.into(),
        };
        Install::new(exe.to_path_buf(), details)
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
        let root = scratch("scan");
        let exe = |folder: &str| root.join(folder).join(EXE_NAME);
        let (known, custom) = (exe("known"), exe("custom"));
        let (other, by_hand) = (exe("other"), exe("by-hand"));
        let dev = root.join(r"dev\target\release").join(EXE_NAME);
        let known_other = exe("known-other");
        let free = ('A'..='Z').find(|letter| !Path::new(&format!(r"{letter}:\")).exists());
        let unplugged = PathBuf::from(format!(r"{}:\Nebula.exe", free.unwrap()));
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
                link(LINK_NAMES[0], &custom, "Nebula"),
                link(LINK_NAMES[0], &other, "Nebula"),
                link("By hand.lnk", &by_hand, ""),
                link(LINK_NAMES[0], &dev, "Nebula"),
                link(LINK_NAMES[0], &exe("gone"), "Nebula"),
                link(LINK_NAMES[0], &unplugged, "Nebula"),
                link("Mine.lnk", &exe("gone"), "Nebula"),
            ],
        };
        fs::write(root.join(r"dev\Cargo.toml"), "").unwrap();

        let scan = scan.only_nebula(&[known.clone(), known_other]);
        let exes: Vec<_> = scan.installs.iter().map(|i| i.exe.clone()).collect();
        assert_eq!(exes, [known.clone(), custom.clone()]);
        let targets: Vec<_> = scan.links.iter().map(|l| l.target.clone()).collect();
        assert_eq!(targets, [known, custom, exe("gone")]);
    }

    #[test]
    fn a_damaged_exe_is_not_another_app() {
        let mut found = Install::new(PathBuf::new(), Details::default());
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

    /// A fresh folder for one test, removed afterwards.
    struct Scratch(PathBuf);

    impl std::ops::Deref for Scratch {
        type Target = Path;
        fn deref(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn scratch(test: &str) -> Scratch {
        let dir = std::env::temp_dir().join(format!("nebula-inst-{}-{test}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    /// The user's folders, all inside `root`.
    fn user_folders(root: &Path) -> Folders {
        let dir = |name: &str| {
            let dir = root.join(name);
            fs::create_dir_all(&dir).unwrap();
            Some(dir)
        };
        Folders {
            desktop: dir("desktop"),
            programs: dir("programs"),
            taskbar: dir("taskbar"),
        }
    }

    fn choices(dir: &Path) -> Choices {
        let dir = Value::from(dir.display().to_string());
        let text = format!(r#"{{"theme":"nebula","location":"custom","customDir":{dir}}}"#);
        parse_choices(&text, theme).unwrap()
    }

    fn shortcut(path: &Path, target: &Path, description: &str) -> Link {
        shortcuts::create(path, target, description).unwrap();
        Link::read(path.to_path_buf()).unwrap()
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
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let result = install_from(&source, &root);
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(result.unwrap_err().contains("Close Nebula first"));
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
    }

    #[test]
    fn shortcuts_and_exes_are_found_wherever_they_are() {
        let root = scratch("find");
        let folders = user_folders(&root);
        let exe = root.join("app").join(EXE_NAME);
        write(&exe, "x");
        let (desktop, pins) = (root.join("desktop"), root.join("taskbar"));
        shortcut(&desktop.join("Chat.lnk"), &exe, "");
        shortcut(&pins.join("Nebula.lnk"), &exe, "Nebula");
        shortcut(&desktop.join("Other.lnk"), &root.join("other.exe"), "");
        write(&desktop.join("Broken.lnk"), "x");

        let gone = root.join("gone").join(EXE_NAME);
        let scan = scan_installs(&[exe.clone(), gone], &folders).unwrap();
        assert_eq!(scan.installs.len(), 1);
        assert!(same_path(&scan.installs[0].exe, &exe));
        let mut names: Vec<_> = scan.links.iter().map(|l| l.path.clone()).collect();
        names.sort();
        assert_eq!(names, [desktop.join("Chat.lnk"), pins.join("Nebula.lnk")]);
        // The file says nothing about itself, so nothing may be done with it.
        assert!(scan.only_nebula(&[exe]).installs.is_empty());
    }

    #[test]
    fn moving_in_clears_old_copies_and_nothing_else() {
        let root = scratch("move");
        let folders = user_folders(&root);
        let (me, dir) = (root.join("download.exe"), root.join("new"));
        write(&me, "new");
        let old = root.join("Nebula").join(EXE_NAME);
        let tools = root.join("Tools").join(EXE_NAME);
        let other = root.join("Other").join(EXE_NAME);
        let by_hand = root.join("by-hand").join(EXE_NAME);
        let installs = vec![
            install(&old, PRODUCT),
            install(&tools, PRODUCT),
            install(&other, "Nebula VPN"),
            install(&by_hand, PRODUCT),
        ];
        write(&old.with_file_name(updater::OLD_NAME), "older");
        let desktop = |name: &str| root.join("desktop").join(name);
        let pin = root.join("taskbar").join("Chat.lnk");
        let links = vec![
            shortcut(&desktop("Nebula.lnk"), &old, "Nebula"),
            shortcut(&root.join("programs").join("Nebula.lnk"), &tools, "Nebula"),
            shortcut(&desktop("VPN.lnk"), &other, ""),
            shortcut(&desktop("By hand.lnk"), &by_hand, ""),
            shortcut(&pin, &old, ""),
        ];
        let scan = Ok(Scan { installs, links });

        let data = root.join("data");
        let exe = move_in(&choices(&dir), &data, &me, scan, &folders).unwrap();
        assert_eq!(fs::read(&exe).unwrap(), b"new");
        assert!(me.is_file() && other.is_file() && by_hand.is_file());
        // A folder goes only if it is named Nebula, and is empty by then.
        assert!(!old.parent().unwrap().exists());
        assert!(!tools.exists() && tools.parent().unwrap().is_dir());
        assert!(!desktop("Nebula.lnk").exists());
        assert!(!root.join("programs").join("Nebula.lnk").exists());
        assert!(desktop("VPN.lnk").is_file() && desktop("By hand.lnk").is_file());
        assert!(same_path(&Link::read(pin).unwrap().target, &exe));
        assert!(is_done(&data));
        // The download was not put there by setup, so it stays.
        assert_eq!(userdata::get(&data, MOVED_KEY), None);
    }

    #[test]
    fn a_refused_setup_changes_nothing() {
        let root = scratch("refused");
        let folders = user_folders(&root);
        let (me, data) = (root.join("download.exe"), root.join("data"));
        write(&me, "new");
        let target = root.join("app").join(EXE_NAME);
        let run = |install: Install| {
            let scan = Scan {
                installs: vec![install],
                links: Vec::new(),
            };
            move_in(&choices(&root.join("app")), &data, &me, Ok(scan), &folders).unwrap_err()
        };
        assert!(run(install(&target, "Nebula VPN")).contains("different app"));
        let mut newer = install(&target, PRODUCT);
        newer.version = (999, 0, 0);
        assert!(run(newer).contains("newer Nebula (999.0.0)"));
        assert_eq!(fs::read(&target).unwrap(), b"old");
        assert!(!is_done(&data));
    }

    #[test]
    fn the_copy_that_ran_setup_is_removed_later() {
        let root = scratch("moved");
        let folders = user_folders(&root);
        let (old, data) = (root.join("Nebula").join(EXE_NAME), root.join("data"));
        let dir = root.join("new");
        let scan = Scan {
            installs: vec![install(&old, PRODUCT)],
            links: Vec::new(),
        };
        userdata::set(&data, DIR_KEY, &old.parent().unwrap().display().to_string()).unwrap();
        let exe = move_in(&choices(&dir), &data, &old, Ok(scan), &folders).unwrap();
        assert!(old.is_file() && userdata::get(&data, MOVED_KEY).is_some());

        // Still running: noted for the next launch.
        remove_moved_for(&exe, &data, |_| true, |_| false);
        assert!(old.is_file() && userdata::get(&data, MOVED_KEY).is_some());
        remove_moved_for(&exe, &data, |_| true, |is_done| is_done());
        assert!(!old.parent().unwrap().exists() && exe.is_file());
        assert_eq!(userdata::get(&data, MOVED_KEY), None);
    }

    #[test]
    fn a_note_about_an_old_copy_cannot_delete_anything_else() {
        let root = scratch("note");
        let me = root.join("app").join(EXE_NAME);
        let built = root.join(r"dev\target\release").join(EXE_NAME);
        let (other, notes) = (root.join("vpn").join(EXE_NAME), root.join("notes.txt"));
        for file in [&me, &built, &other, &notes] {
            write(file, "x");
        }
        write(&root.join(r"dev\Cargo.toml"), "");
        for file in [&me, &built, &other, &notes] {
            userdata::set(&root, MOVED_KEY, &file.display().to_string()).unwrap();
            let is_nebula = |path: &Path| path != other;
            remove_moved_for(&me, &root, is_nebula, |is_done| is_done());
            assert!(file.is_file(), "{}", file.display());
            assert_eq!(userdata::get(&root, MOVED_KEY), None);
        }
    }

    #[test]
    fn shortcuts_follow_their_boxes() {
        let root = scratch("boxes");
        let folders = user_folders(&root);
        let exe = root.join("app").join(EXE_NAME);
        write(&exe, "x");
        let own = root.join("desktop").join("Nebula.lnk");
        let start = root.join("programs").join("Nebula.lnk");
        sync_shortcuts(&exe, &folders, true, true).unwrap();
        assert!(own.is_file() && start.is_file());
        let mine = root.join("desktop").join("Mine.lnk");
        shortcut(&mine, &exe, "Nebula");
        sync_shortcuts(&exe, &folders, false, true).unwrap();
        assert!(!own.exists() && start.is_file() && mine.is_file());

        // Without a folder only a wanted shortcut is an error.
        let none = Folders::default();
        sync_shortcuts(&exe, &none, false, false).unwrap();
        assert!(sync_shortcuts(&exe, &none, true, false).is_err());
    }

    #[test]
    fn another_apps_shortcut_is_left_alone() {
        let root = scratch("foreign");
        let folders = user_folders(&root);
        let exe = root.join("app").join(EXE_NAME);
        write(&exe, "x");
        let vpn = root.join("vpn").join(EXE_NAME);
        fs::create_dir_all(vpn.parent().unwrap()).unwrap();
        // A real program of another maker, under the same name.
        fs::copy(system_exe("ping.exe"), &vpn).unwrap();
        let taken = root.join("desktop").join(LINK_NAMES[0]);
        shortcut(&taken, &vpn, "Nebula");

        sync_shortcuts(&exe, &folders, true, false).unwrap();
        assert!(same_path(&Link::read(taken.clone()).unwrap().target, &vpn));
        let spare = root.join("desktop").join(LINK_NAMES[1]);
        assert!(same_path(&Link::read(spare.clone()).unwrap().target, &exe));
        // Setup knows its own again under that name.
        sync_shortcuts(&exe, &folders, false, false).unwrap();
        assert!(taken.is_file() && !spare.exists());

        write(&spare, "not a shortcut");
        let error = sync_shortcuts(&exe, &folders, true, false).unwrap_err();
        assert!(error.contains("other apps"), "{error}");
    }
}
