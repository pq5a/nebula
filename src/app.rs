//! The window, its panes and dock, and everything that happens to them.

use std::{
    cell::RefCell,
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

use serde_json::{json, Value};
use tao::{
    event::{Event, StartCause, WindowEvent},
    event_loop::{ControlFlow, EventLoop, EventLoopProxy},
    platform::windows::WindowExtWindows,
    window::{Fullscreen, Icon, ResizeDirection, Window, WindowBuilder},
};
use wry::{Rect, WebContext, WebView, WebViewExtWindows, RGBA};

use crate::{
    accounts::{self, Secret},
    background,
    backup::{self, Backup},
    badge, dialogs,
    dock::{self, Dock},
    flavor, fonts, foreground,
    form::{self, Answer, Limit, Task},
    instance,
    links::{self, Sender as PageSender},
    lock,
    lock_state::{self, Shown},
    lookup::{self, Avatar},
    memory,
    message::{PageMessage, WindowCommand},
    pane,
    places::{self, Place},
    popups, prefs,
    saver::{Saved, Saver},
    setup,
    siblings::{self, News},
    startup, themes,
    timers::Timers,
    tray::{self, Tray},
    trim,
    updater::{self, Offer},
    userdata, vencord, vencord_data,
    weather::Weather,
    window_state::{self, WindowState},
    wipe, APP_NAME,
};

/// Browser profile folder of the right-hand pane, so it has its own login.
const RIGHT_PANE_PROFILE: &str = "right-pane";
/// How long the browser may take to forget a login.
const CLEAR_LIMIT: Duration = Duration::from_secs(30);
/// A little longer than `FLUSH_LIMIT` in vencord_data.js.
const VENCORD_FLUSH_DELAY: Duration = Duration::from_millis(2300);
const EXPORT_NAME: &str = "nebula-export.json";
/// A client that was just closed holds its profile for a moment, so opening one is retried.
const OPEN_RETRY_DELAY: Duration = Duration::from_millis(150);
const OPEN_RETRIES: u32 = 20;
/// Switching away briefly should not cost anything on the way back.
const LOW_MEMORY_DELAY: Duration = Duration::from_secs(20);
/// A window that is minimized or beside the clock is not about to be looked at again.
const HIDDEN_LOW_MEMORY_DELAY: Duration = Duration::from_secs(5);
/// How often Discord's page may open one of Nebula's questions or a file dialog, another window,
/// or start a place search. People stay well below these. Scripts in a loop do not.
const QUESTIONS: (usize, Duration) = (20, Duration::from_secs(60));
const NEW_WINDOWS: (usize, Duration) = (5, Duration::from_secs(60));
const PLACE_SEARCHES: (usize, Duration) = (40, Duration::from_secs(10));
/// The window reports every step of a drag, so its place is saved once it rests.
const SAVE_WINDOW_DELAY: Duration = Duration::from_secs(1);

/// Without `Debug`, as some of these carry passwords.
pub enum AppEvent {
    /// A message from the page in view number `view`.
    Page {
        view: u64,
        sender: PageSender,
        body: String,
    },
    /// A view started showing another page, or the same one again.
    PageStarted {
        view: u64,
    },
    /// The page's title names `count` unread mentions.
    Unread {
        view: u64,
        count: u32,
    },
    /// The site could not be reached.
    PageFailed {
        view: u64,
        url: String,
    },
    /// A page asked for a new window that belongs in its pane.
    OpenInPane {
        view: u64,
        url: String,
    },
    DockReady,
    DockFocused,
    DockResize(ResizeDirection),
    /// F11 was pressed in the dock.
    DockFullscreen,
    Weather {
        report: String,
        /// Which choice of place it is for.
        choice: u32,
    },
    /// The dock's notes were saved, or not.
    NotesSaved(Saved),
    /// The dock has to be told again what is saved.
    CardsWanted,
    /// The dock's timer that ends at this time has ended.
    TimerDue(u64),
    /// This window is the one to sound the alarm.
    Chime,
    /// A picture was saved or removed for the pane that asked for it.
    BackgroundSaved {
        pane: usize,
        result: Result<(), String>,
    },
    /// The picture as JSON, or `null`, read for background change number `change`.
    BackgroundLoaded {
        target: BackgroundTarget,
        change: u32,
        image: String,
    },
    /// Chosen from the icon beside the clock.
    ShowWindow,
    NewWindow,
    Quit,
    /// Another Nebula window did something this one has to know.
    News(News),
    /// Nebula was started again while it runs.
    SecondStart,
    /// Explorer started again without Nebula's icon.
    TaskbarCreated,
    /// The window has a new taskbar button, without the badge.
    TaskbarButtonCreated,
    ForegroundChanged,
    /// Nebula has been in the background for a while since switch number `switch`.
    StillInBackground {
        switch: u32,
    },
    /// Time to see whether to give memory back.
    TrimCheck,
    /// What Nebula and its browser hold, in bytes, and how many windows share it.
    MemoryMeasured {
        used: u64,
        windows: u32,
    },
    /// The browser had its time to let go of memory.
    Trimmed(usize),
    /// A user ID typed into the dock.
    Lookup(String),
    SaveAvatar(Avatar),
    /// `false` means the user closed the dialog.
    AvatarSaved {
        id: String,
        result: Result<bool, String>,
    },
    /// The JSON answer to a place search.
    PlacesFound {
        view: u64,
        answer: String,
    },
    /// `false` means the user closed the dialog.
    Exported {
        view: u64,
        result: Result<bool, String>,
    },
    BackupRead {
        view: u64,
        result: Result<Option<Backup>, String>,
    },
    /// For form number `form`: the accounts, and how many more of them are damaged.
    BackupUnlocked {
        form: u64,
        result: Result<(Vec<accounts::Account>, usize), String>,
    },
    /// An import is on the disk.
    Restored {
        view: u64,
        result: Result<accounts::Merged, String>,
    },
    /// A message from Nebula's own form number `form`.
    Form {
        form: u64,
        body: Secret,
    },
    /// The form added or removed an account.
    AccountsChanged {
        form: u64,
        result: Result<Vec<accounts::Entry>, String>,
    },
    /// The account to switch to, with its password.
    AccountFound {
        form: u64,
        result: Result<accounts::Account, String>,
    },
    /// A setting could not be saved.
    SaveFailed(String),
    /// The other windows are closed, so the login they share can be cleared.
    SignOut {
        view: u64,
    },
    /// The fonts on this PC.
    FontsFound {
        view: u64,
        names: Vec<String>,
    },
    /// Clearing number `clear` of a browser profile ended, or took too long.
    BrowserCleared {
        clear: u64,
        result: Result<(), String>,
    },
    /// The scripts for the login page that takes the place of view number `view`.
    LoginReady {
        view: u64,
        scripts: Vec<String>,
    },
    /// The scripts for the second client, which are also kept for trying again.
    SplitReady {
        scripts: Vec<String>,
        retries_left: u32,
    },
    /// A check ended. `view` is the one whose user asked for it, if anyone did.
    UpdateChecked {
        view: Option<u64>,
        result: Result<Option<Offer>, String>,
    },
    /// Percent.
    UpdateProgress(u8),
    UpdateDownloaded,
    /// The new version is in place, but does not run yet.
    UpdateInstalled(updater::Installed),
    /// The pages had their time to hand over what Vencord saved.
    InstallUpdate,
    UpdateFailed(String),
    WipeCommand {
        form: u64,
        result: Result<String, String>,
    },
    SetupFinished(Result<PathBuf, String>),
    /// A message from lock screen number `cover`.
    Cover {
        cover: u64,
        body: String,
    },
    PinChecked {
        cover: u64,
        result: lock::Check,
    },
    PinSaved {
        cover: u64,
        result: Result<(), String>,
    },
    /// Time to try again to make the lock screen.
    RetryCover {
        retries_left: u32,
    },
}

/// Which views a background picture is for.
#[derive(Clone, Copy, Debug)]
pub enum BackgroundTarget {
    /// A view's number.
    Pane(u64),
    Dock,
    Cover,
    All,
}

/// The lock screen. It lies where the Discord panes are, which are hidden meanwhile.
struct Cover {
    // Declared first so the view is dropped before the context it uses.
    view: WebView,
    _context: WebContext,
    number: u64,
    mode: lock::Mode,
    /// A PIN is being checked or saved.
    is_busy: bool,
    /// The right PIN was entered, or a new one saved.
    is_passed: bool,
}

/// A lock screen that is not there yet. Discord is hidden already.
struct NextCover {
    mode: lock::Mode,
    /// There is a timer that tries again.
    is_waiting: bool,
    /// The user was told that it cannot be made.
    has_failed: bool,
}

impl Cover {
    fn call(&self, function: &str, argument: &str) {
        run_script(Some(&self.view), &pane::page_call(function, argument));
    }
}

/// A wipe that waits for the browser to forget everything.
struct Wiping {
    /// What the form shows then.
    command: String,
    /// The clearings that have not ended.
    clears: Vec<u64>,
    error: Option<String>,
}

/// Nebula's own page for passwords and questions. It lies where the Discord panes are, which are
/// hidden meanwhile. There is never more than one.
struct Form {
    // Declared first so the view is dropped before the context it uses.
    view: WebView,
    _context: WebContext,
    number: u64,
    /// The pane that asked for it.
    pane: usize,
    task: Task,
    /// The user answered, and that is being dealt with.
    is_busy: bool,
}

impl Form {
    fn call(&self, function: &str, argument: &str) {
        run_script(
            Some(&self.view),
            &format!("window.{function} && window.{function}({argument});"),
        );
    }

    fn fail(&mut self, error: &str) {
        self.is_busy = false;
        self.call("__nebulaFormError", &js_string(error));
    }
}

/// A login that is filled in once the login page Nebula opens for it has loaded.
struct PendingLogin {
    account: accounts::Account,
    /// The clearing that signs the old account out, until it ends.
    clear: Option<u64>,
    /// Set once the signed-out page is gone and the login page took its place.
    is_open: bool,
}

/// What Nebula keeps about each pane besides its view.
struct PaneState {
    /// A new number for every view, so messages from the one it replaced can be dropped.
    view: u64,
    login: Option<PendingLogin>,
    /// The page to open again, while Nebula shows its own page in its place.
    failed_url: Option<String>,
    unread: u32,
    /// Whether its page is sending or showing live video.
    is_streaming: bool,
    is_in_call: bool,
    /// The email of the account its page last said is signed in.
    email: String,
}

impl PaneState {
    fn new(view: u64) -> Self {
        Self {
            view,
            login: None,
            failed_url: None,
            unread: 0,
            is_streaming: false,
            is_in_call: false,
            email: String::new(),
        }
    }

    /// Whether the page is being signed out, and may already have lost some of its data.
    fn is_signing_out(&self) -> bool {
        self.login.as_ref().is_some_and(|login| !login.is_open)
    }
}

/// The update the user is offered, and how far it is.
#[derive(Default)]
struct Update {
    /// `None` once the user answered "Later".
    offer: Option<Offer>,
    /// The view whose user asked for it. The first pane shows it otherwise.
    view: Option<u64>,
    is_downloading: bool,
    /// Whether the last answer was yes. A page that was reloaded meanwhile can take it back.
    is_wanted: bool,
    /// Set if it is in place but could neither be started nor undone.
    installed: Option<updater::Installed>,
}

/// The view that gets the keyboard back when the window does.
#[derive(Clone, Copy, PartialEq)]
enum Focused {
    Pane(usize),
    Dock,
}

pub struct App {
    pub window: Window,
    pub data_dir: PathBuf,
    /// Whether another copy was here first. That one has the icon beside the clock and saves its
    /// place, and this one just closes.
    is_extra: bool,
    proxy: EventLoopProxy<AppEvent>,

    // Views are declared before their contexts so they are dropped first.
    pub panes: Vec<WebView>,
    contexts: Vec<WebContext>,
    /// One for each pane.
    states: Vec<PaneState>,
    last_view: u64,
    focused: Focused,
    pub dock: Option<Dock>,
    weather: Weather,
    is_foreground: bool,
    /// Counts every switch to or from Nebula, so a late timer can tell it is out of date.
    foreground_switches: u32,
    timers: Timers<AppEvent>,
    trims: trim::Schedule,
    /// Takes the browsers whose memory is to be measured.
    memory_jobs: Sender<Vec<u32>>,
    has_background: bool,
    /// Counts picture changes, so one that loaded too late can be dropped.
    background_changes: u32,
    /// An export or import is choosing its file or being saved.
    is_moving_data: bool,
    questions: Limit,
    new_windows: Limit,
    place_searches: Limit,
    is_maximized: bool,
    is_minimized: bool,
    /// Where the window is when it is not full screen, and when to save that.
    window_state: Option<WindowState>,
    save_window_at: Option<Instant>,
    /// The whole window is full screen, with everything in its usual place.
    is_fullscreen: bool,
    /// The pane whose page went full screen. It alone fills the window.
    fullscreen_pane: Option<usize>,
    tray: Option<Tray>,
    /// Of the panes, where 1 is their normal size.
    zoom: f64,
    /// The badge that is on the taskbar button.
    shown_badge: u32,

    // Replayed to the dock whenever it opens.
    dock_profile: Option<String>,
    pub dock_weather: Option<String>,
    dock_palette: Option<String>,

    /// Over the panes while Nebula is locked, or while the user sets a PIN.
    cover: Option<Cover>,
    /// The one to make, which has to wait while the window is minimized.
    next_cover: Option<NextCover>,
    /// What each view was last told about its place, by view number and function. The dock is 0.
    sent: RefCell<BTreeMap<(u64, &'static str), String>>,
    /// The second client is being prepared.
    is_splitting: bool,
    form: Option<Form>,

    is_in_setup: bool,
    installed_exe: Option<PathBuf>,
    /// Setup is putting Nebula in its folder, which must not be cut short.
    is_installing: bool,
    /// The window was closed while installing, which has to finish first.
    closes_after_install: bool,

    /// As last shown, without passwords. Read again before an account is used.
    saved_accounts: Vec<accounts::Entry>,
    accounts_file: PathBuf,
    vencord_writer: vencord_data::Writer,
    saver: Saver,

    update_jobs: Sender<updater::Job>,
    update: Update,
    is_page_ready: bool,
    /// Set once the browser data was wiped, so nothing is saved again.
    is_wiped: bool,
    wiping: Option<Wiping>,
}

/// Names the dock in `App::sent`, where the views of the panes are counted from 1.
const DOCK_VIEW: u64 = 0;

/// Quotes text as a JavaScript string literal.
fn js_string(text: &str) -> String {
    Value::from(text).to_string()
}

fn run_script(view: Option<&WebView>, script: &str) {
    if let Some(view) = view {
        if let Err(e) = view.evaluate_script(script) {
            eprintln!("could not run a page script: {e}");
        }
    }
}

/// Tells the user about a problem. The message waits for its button on a thread of its own, so
/// every window goes on working.
fn show_error(text: String) {
    eprintln!("{text}");
    thread::spawn(move || updater::show_error(&text));
}

/// Says so once if settings cannot be saved. Each further one would fail the same way.
fn report(what: &str, result: std::io::Result<()>) {
    static HAS_SHOWN: AtomicBool = AtomicBool::new(false);
    if let Err(e) = result {
        if HAS_SHOWN.swap(true, Ordering::Relaxed) {
            eprintln!("could not save {what}: {e}");
        } else {
            show_error(format!(
                "Nebula could not save {what}: {e}\n\nChanges to the settings may be lost when \
                 Nebula closes. Check that the disk is not full."
            ));
        }
    }
}

/// Where the browser profile of pane number `pane` is.
fn profile_dir(data_dir: &Path, pane: usize) -> PathBuf {
    if pane == 0 {
        data_dir.to_path_buf()
    } else {
        data_dir.join(RIGHT_PANE_PROFILE)
    }
}

fn found_status(offer: &Offer) -> Value {
    json!({ "state": "found", "version": offer.version, "notes": offer.notes })
}

fn saved_zoom(data_dir: &Path) -> f64 {
    f64::from(prefs::zoom(data_dir)) / 100.0
}

fn webview_error(error: &wry::Error) -> String {
    if wry::webview_version().is_err() {
        return "Nebula needs Microsoft Edge WebView2, which is missing on this PC. Install the \
                \"Evergreen\" version from https://developer.microsoft.com/microsoft-edge/webview2/ \
                and start Nebula again."
            .into();
    }
    format!(
        "Nebula could not open Microsoft Edge WebView2, which shows Discord. Close any other \
         copy of Nebula and try again. If that does not help, restart the PC, or repair \
         \"Microsoft Edge WebView2 Runtime\" in Windows' list of installed apps.\n\n{error}"
    )
}

fn background_color(data_dir: &Path) -> RGBA {
    if prefs::performance(data_dir) {
        return themes::PLAIN_BACKGROUND;
    }
    themes::window_background(
        &themes::saved_theme(data_dir),
        themes::saved_custom(data_dir).as_ref(),
    )
}

/// Opens the first view. The browser of a copy that is closing may still be in the way.
fn open_with_retries(mut open: impl FnMut() -> wry::Result<WebView>) -> wry::Result<WebView> {
    for _ in 0..OPEN_RETRIES {
        match open() {
            // Without WebView2 there is nothing to wait for.
            Err(_) if wry::webview_version().is_ok() => thread::sleep(OPEN_RETRY_DELAY),
            result => return result,
        }
    }
    open()
}

impl App {
    pub fn new(
        event_loop: &EventLoop<AppEvent>,
        data_dir: PathBuf,
        icon: Option<Icon>,
        is_extra: bool,
    ) -> Result<Self, String> {
        let proxy = event_loop.create_proxy();
        userdata::on_error({
            let proxy = proxy.clone();
            move |error| {
                let _ = proxy.send_event(AppEvent::SaveFailed(error));
            }
        });
        userdata::move_old_files(&data_dir);
        let background = background_color(&data_dir);
        let is_in_setup = !setup::is_done(&data_dir);
        let dock_on = !is_in_setup && dock::is_wanted(&data_dir);
        // Checking Vencord takes a moment, so it is done while the window opens.
        let scripts = (!is_in_setup).then(|| {
            let data_dir = data_dir.clone();
            thread::spawn(move || pane::page_scripts(&data_dir, &data_dir, dock_on))
        });
        let window_state = {
            let number = if is_extra {
                instance::window_number()
            } else {
                0
            };
            window_state::load(&data_dir, event_loop, number)
        };
        let builder = WindowBuilder::new()
            .with_title(APP_NAME)
            .with_decorations(false)
            .with_window_icon(icon)
            .with_background_color(background)
            .with_always_on_top(prefs::on_top(&data_dir));
        let window = window_state::build(builder, event_loop, window_state.as_ref())
            .map_err(|e| format!("Nebula could not open its window: {e}"))?;
        // Shown in the theme's colour while the page loads.
        window_state::show(
            &window,
            window_state.is_some_and(|state| state.is_maximized),
        );

        // Setup has not asked yet whether Vencord is wanted.
        if prefs::vencord(&data_dir) && !is_extra && !is_in_setup {
            vencord::spawn_update(data_dir.clone());
        }

        let mut context = WebContext::new(Some(data_dir.clone()));
        let bounds = pane::rects(&window, dock_on.then(|| dock::side(&data_dir)), 1).remove(0);
        let scripts = scripts
            .map(|scripts| scripts.join())
            .transpose()
            .map_err(|_| "Nebula could not prepare its page.")?;
        let first_view = 1;
        let first_pane = open_with_retries(|| match &scripts {
            Some(scripts) => pane::build_discord(
                &window,
                &mut context,
                scripts,
                background,
                pane::Client {
                    view: first_view,
                    is_split: false,
                    url: pane::DISCORD_URL,
                },
                proxy.clone(),
                bounds,
            ),
            None => pane::build_setup(
                &window,
                &mut context,
                first_view,
                &data_dir,
                background,
                proxy.clone(),
                bounds,
            ),
        })
        .map_err(|e| webview_error(&e))?;
        let old_profile_dir = data_dir.clone();
        thread::spawn(move || dock::remove_old_profile(&old_profile_dir));

        let update_jobs = updater::start(data_dir.clone(), proxy.clone(), !is_extra);
        // Setup may be about to put Nebula somewhere else.
        if !is_in_setup {
            startup::refresh_path();
        }

        let accounts_file = data_dir.join(accounts::FILE_NAME);
        let memory_jobs = memory::start(proxy.clone());
        let mut app = Self {
            window,
            is_extra,
            proxy,
            panes: vec![first_pane],
            contexts: vec![context],
            states: vec![PaneState::new(first_view)],
            last_view: first_view,
            focused: Focused::Pane(0),
            dock: None,
            weather: Weather::new(places::saved(&data_dir, places::WEATHER_KEY)),
            is_foreground: true,
            foreground_switches: 0,
            timers: Timers::new(),
            trims: trim::Schedule::new(Instant::now()),
            memory_jobs,
            has_background: background::is_wanted(&data_dir),
            background_changes: 0,
            is_moving_data: false,
            questions: Limit::new(QUESTIONS.0, QUESTIONS.1),
            new_windows: Limit::new(NEW_WINDOWS.0, NEW_WINDOWS.1),
            place_searches: Limit::new(PLACE_SEARCHES.0, PLACE_SEARCHES.1),
            is_maximized: false,
            is_minimized: false,
            window_state,
            save_window_at: None,
            is_fullscreen: false,
            fullscreen_pane: None,
            tray: None,
            zoom: saved_zoom(&data_dir),
            shown_badge: 0,
            dock_profile: None,
            dock_weather: None,
            dock_palette: None,
            cover: None,
            next_cover: None,
            sent: RefCell::default(),
            is_splitting: false,
            form: None,
            is_in_setup,
            installed_exe: None,
            is_installing: false,
            closes_after_install: false,
            saved_accounts: Vec::new(),
            accounts_file,
            vencord_writer: vencord_data::Writer::start(),
            saver: Saver::start(),
            update_jobs,
            update: Update::default(),
            is_page_ready: false,
            is_wiped: false,
            wiping: None,
            data_dir,
        };
        if !is_in_setup {
            app.zoom_pane(0);
            // A window opened beside an unlocked one belongs to the same session.
            let is_open = is_extra && lock::is_any_unlocked();
            if lock::is_set(&app.data_dir) && !is_open {
                app.cover(lock::Mode::Unlock);
            }
            app.sync_unlocked();
        }
        if dock_on {
            app.open_dock();
        }
        tray::watch(app.window_handle(), app.proxy.clone());
        siblings::watch(app.window_handle(), app.proxy.clone());
        app.sync_tray();
        foreground::watch(app.proxy.clone());
        app.send_later(trim::FIRST_LOOK, AppEvent::TrimCheck);
        Ok(app)
    }

    pub fn run(mut self, event_loop: EventLoop<AppEvent>) -> ! {
        event_loop.run(move |event, _, control_flow| {
            // `Exit` must stick, so only the non-final state is reset.
            if *control_flow != ControlFlow::Exit {
                *control_flow = ControlFlow::Wait;
            }
            match event {
                Event::NewEvents(StartCause::Init) => {
                    self.layout();
                    self.remember_window();
                    self.window.request_redraw();
                }
                Event::WindowEvent { event, .. } => match event {
                    WindowEvent::CloseRequested => self.close(control_flow),
                    WindowEvent::Moved(_) => self.remember_window(),
                    WindowEvent::Resized(_) => self.on_resized(),
                    // A maximized window can move to another scale without changing size.
                    WindowEvent::ScaleFactorChanged { .. } => self.layout(),
                    WindowEvent::Focused(true) => {
                        self.retry_failed_cover();
                        self.focus_view();
                    }
                    _ => {}
                },
                Event::UserEvent(event) => self.on_event(event, control_flow),
                Event::LoopDestroyed => {
                    self.save_window();
                    userdata::flush();
                    self.vencord_writer.flush();
                    if self.saver.finish(&self.data_dir) {
                        updater::show_error(
                            "Nebula could not save the last changes to your notes.",
                        );
                    }
                    // Removes the icon, which would stay until the mouse passes over it.
                    self.tray = None;
                    return;
                }
                _ => {}
            }
            for event in self.timers.take_due(Instant::now()) {
                if *control_flow != ControlFlow::Exit {
                    self.on_event(event, control_flow);
                }
            }
            if self.save_window_at.is_some_and(|at| at <= Instant::now()) {
                self.save_window();
            }
            let next = self.save_window_at.into_iter().chain(self.timers.next());
            if let (ControlFlow::Wait, Some(at)) = (*control_flow, next.min()) {
                *control_flow = ControlFlow::WaitUntil(at);
            }
        })
    }

    fn send_later(&self, delay: Duration, event: AppEvent) {
        self.timers.add(delay, event);
    }

    /// Notes where the window is. Only its normal place counts, as maximizing, minimizing and
    /// full screen all come back to it.
    fn remember_window(&mut self) {
        if self.covers_screen() || self.window.is_minimized() {
            return;
        }
        let Some(mut state) = window_state::current(&self.window) else {
            return;
        };
        if !window_state::is_normal(&self.window) {
            // Hidden, or maximized: the area it has now is not the one to come back to.
            let Some(known) = self.window_state.filter(|_| self.window.is_visible()) else {
                return;
            };
            state.area = known.area;
        }
        if self.window_state != Some(state) {
            self.window_state = Some(state);
            self.save_window_at = Some(Instant::now() + SAVE_WINDOW_DELAY);
        }
    }

    fn save_window(&mut self) {
        if self.save_window_at.take().is_none() || self.is_wiped || self.is_extra {
            return;
        }
        if let Some(state) = self.window_state {
            report(
                "the window's place",
                userdata::set_later(&self.data_dir, window_state::KEY, &state.to_text()),
            );
        }
    }

    /// Ends Nebula, once an install that is running is done. Half of one could leave no Nebula.
    fn quit(&mut self, control_flow: &mut ControlFlow) {
        if self.is_installing {
            self.closes_after_install = true;
            self.call_page(0, "__nebulaSetupClosing", "");
        } else {
            *control_flow = ControlFlow::Exit;
        }
    }

    /// Hides Nebula if it can be reached from beside the clock, and quits otherwise.
    fn close(&mut self, control_flow: &mut ControlFlow) {
        // The last window left is the one that stays beside the clock.
        if self.is_extra && instance::take_over() {
            self.is_extra = false;
            instance::listen(self.proxy.clone());
            self.sync_tray();
        }
        // Asked again now, as a hidden window without an icon could not be brought back.
        let can_hide = !self.is_in_setup
            && !self.is_wiped
            && self.tray.as_ref().is_some_and(|tray| tray.ensure());
        if !can_hide {
            return self.quit(control_flow);
        }
        self.leave_fullscreen();
        self.settle_minimized();
        self.window.set_visible(false);
        // A typed password must not wait there for whoever opens the window next.
        self.close_form();
        self.on_foreground_changed();
        // For the user this closed Nebula, so it asks when it comes back. Without a PIN it does not
        // count as unlocked either, as another window may set one meanwhile.
        self.sync_unlocked();
        self.follow_lock();
    }

    /// Locks or unlocks this window, which was hidden, to match the ones that are still open.
    fn follow_lock(&mut self) {
        let has_pin = lock::is_set(&self.data_dir);
        let is_any_unlocked = lock::is_any_unlocked();
        self.take_lock_step(lock_state::follow(has_pin, is_any_unlocked, self.shown()));
    }

    fn take_lock_step(&mut self, step: lock_state::Step) {
        if self.is_in_setup || self.is_wiped {
            return;
        }
        match step {
            lock_state::Step::Stay => return,
            lock_state::Step::Lock => self.cover(lock::Mode::Unlock),
            lock_state::Step::Open => self.uncover(),
        }
        self.sync_unlocked();
    }

    /// Lets the other windows know whether this one is unlocked.
    fn sync_unlocked(&self) {
        let is_visible = self.window.is_visible();
        lock::set_unlocked(lock_state::counts_as_unlocked(is_visible, self.shown()));
    }

    fn show_window(&mut self) {
        if !self.window.is_visible() {
            self.follow_lock();
        }
        self.window.set_visible(true);
        self.sync_unlocked();
        self.sync_weather();
        if self.window.is_minimized() {
            self.window.set_minimized(false);
        }
        self.window.set_focus();
    }

    /// tao misses it when Windows minimizes the window. Changing anything about the window then
    /// would leave it unable to come back, so tao is told first.
    fn settle_minimized(&self) {
        if self.window.is_minimized() {
            self.window.set_minimized(true);
        }
    }

    /// The icon beside the clock is only there while closing hides the window.
    fn sync_tray(&mut self) {
        if self.is_extra || !prefs::close_to_tray(&self.data_dir) {
            self.tray = None;
        } else if self.tray.as_ref().is_none_or(|tray| !tray.ensure()) {
            // Dropped before the new one is made, as both would use the same place.
            self.tray = None;
            let tooltip = badge::tooltip(self.unread());
            self.tray = Tray::new(self.window_handle(), tooltip);
        }
        if self.tray.is_none() && !self.window.is_visible() {
            self.show_window();
        }
    }

    fn unread(&self) -> u32 {
        if !prefs::badge(&self.data_dir) {
            return 0;
        }
        self.states
            .iter()
            .fold(0, |total, state| total.saturating_add(state.unread))
    }

    fn sync_badge(&mut self) {
        let unread = self.unread();
        if let Some(tray) = &mut self.tray {
            tray.set_tooltip(badge::tooltip(unread));
        }
        if badge::shown(unread) != self.shown_badge {
            self.draw_badge();
        }
    }

    fn draw_badge(&mut self) {
        let unread = self.unread();
        self.shown_badge = badge::shown(unread);
        let icon = (unread > 0)
            .then(|| Icon::from_rgba(badge::draw(unread), badge::SIZE, badge::SIZE).ok())
            .flatten();
        self.window.set_overlay_icon(icon.as_ref());
    }

    fn zoom_pane(&self, pane: usize) {
        if let Some(Err(e)) = self.panes.get(pane).map(|view| view.zoom(self.zoom)) {
            eprintln!("could not zoom a page: {e}");
        }
    }

    fn set_on_top(&self, is_on: bool) {
        self.settle_minimized();
        self.window.set_always_on_top(is_on);
    }

    /// `is_window` keeps the usual layout, `pane` gives the whole screen to one pane.
    fn set_fullscreen(&mut self, is_window: bool, pane: Option<usize>) {
        let was_on = self.covers_screen();
        let old_pane = self.fullscreen_pane;
        self.is_fullscreen = is_window;
        self.fullscreen_pane = pane;
        match (was_on, is_window || pane.is_some()) {
            (false, true) => self.cover_screen(true),
            (true, false) => self.cover_screen(false),
            _ => {}
        }
        if pane != old_pane {
            for (index, view) in self.panes.iter().enumerate() {
                let is_shown = pane.is_none_or(|pane| pane == index);
                let _ = view.set_visible(is_shown && !self.hides_panes());
            }
            if let Some(dock) = &self.dock {
                let _ = dock.view.set_visible(pane.is_none());
            }
            if let Some(pane) = pane {
                self.focused = Focused::Pane(pane);
            }
            self.focus_view();
            self.sync_weather();
        }
        self.layout();
    }

    fn cover_screen(&self, is_on: bool) {
        let is_maximized = self.window_state.is_some_and(|state| state.is_maximized);
        if is_on {
            // A maximized window would stop at the taskbar.
            if is_maximized {
                self.window.set_maximized(false);
            }
            // The shadow takes a pixel from every edge.
            self.window.set_undecorated_shadow(false);
            self.window
                .set_fullscreen(Some(Fullscreen::Borderless(None)));
        } else {
            self.window.set_fullscreen(None);
            self.window.set_undecorated_shadow(true);
            if is_maximized {
                self.window.set_maximized(true);
            }
        }
    }

    fn leave_fullscreen(&mut self) {
        if let Some(pane) = self.fullscreen_pane {
            run_script(
                self.panes.get(pane),
                "document.fullscreenElement && document.exitFullscreen();",
            );
        }
        self.set_fullscreen(false, None);
    }

    /// Goes back to showing every pane, for when the page that filled the window is gone.
    fn show_all_panes(&mut self) {
        if self.fullscreen_pane.is_some() {
            self.set_fullscreen(self.is_fullscreen, None);
        }
    }

    fn toggle_fullscreen(&mut self) {
        if self.covers_screen() {
            self.leave_fullscreen();
        } else {
            self.set_fullscreen(true, None);
        }
    }

    fn layout(&self) {
        // A minimized window is tiny; keep the last layout until it returns.
        if self.window.is_minimized() || self.window.inner_size().width == 0 {
            return;
        }
        if let Some(view) = self.fullscreen_pane.and_then(|pane| self.panes.get(pane)) {
            if let Some(bounds) = pane::rects(&self.window, None, 1).pop() {
                let _ = view.set_bounds(bounds);
            }
            self.send_edges();
            return;
        }
        let bounds = pane::rects(&self.window, self.dock_side(), self.panes.len());
        for (view, bounds) in self.panes.iter().zip(bounds) {
            let _ = view.set_bounds(bounds);
        }
        if let Some(dock) = &self.dock {
            let _ = dock
                .view
                .set_bounds(pane::dock_rect(&self.window, dock.side));
        }
        if let Some(cover) = &self.cover {
            let _ = cover.view.set_bounds(self.pane_bounds(0, 1));
        }
        if let Some(form) = &self.form {
            let _ = form.view.set_bounds(self.pane_bounds(0, 1));
        }
        self.send_edges();
        self.send_spans();
    }

    /// The side the dock is on while it is open.
    fn dock_side(&self) -> Option<dock::Side> {
        self.dock.as_ref().map(|dock| dock.side)
    }

    /// Which of the pane's sides can be dragged to resize the window.
    fn edges(&self, pane: usize) -> Value {
        let (left, right) = if self.fullscreen_pane == Some(pane) {
            (true, true)
        } else {
            pane::window_edges(pane, self.panes.len(), self.dock_side())
        };
        json!({ "left": left, "right": right, "fullscreen": self.covers_screen() })
    }

    /// Whether a view was not told this last time. Dragging an edge would say it at every step.
    fn is_news(&self, view: u64, function: &'static str, argument: &str) -> bool {
        let mut sent = self.sent.borrow_mut();
        let last = sent.entry((view, function)).or_default();
        let is_news = last != argument;
        if is_news {
            *last = argument.to_owned();
        }
        is_news
    }

    /// Tells every view about its place again, for one that was not ready to hear it before.
    fn resend_place(&self) {
        self.sent.borrow_mut().clear();
        self.send_edges();
        self.send_spans();
    }

    fn send_edges(&self) {
        const EDGES: &str = "__nebulaEdges";
        for (pane, state) in self.states.iter().enumerate() {
            let edges = self.edges(pane).to_string();
            if self.is_news(state.view, EDGES, &edges) {
                self.call_page(pane, EDGES, &edges);
            }
        }
        let (left, right) = pane::window_edges(0, 1, self.dock_side());
        let edges =
            json!({ "left": left, "right": right, "fullscreen": self.covers_screen() }).to_string();
        if let Some(cover) = &self.cover {
            if self.is_news(cover.number, EDGES, &edges) {
                cover.call(EDGES, &edges);
            }
        }
        if let Some(form) = &self.form {
            form.call(EDGES, &edges);
        }
        self.send_dock_maximized();
    }

    /// The dock hides its edges while the window cannot be resized.
    fn send_dock_maximized(&self) {
        const MAXIMIZED: &str = "__nebulaMaximized";
        if let Some(dock) = &self.dock {
            let is_fixed = (self.is_maximized || self.covers_screen()).to_string();
            if self.is_news(DOCK_VIEW, MAXIMIZED, &is_fixed) {
                dock.call(MAXIMIZED, &is_fixed);
            }
        }
    }

    /// Tells every view which part of the window it covers, so one picture runs across them all.
    fn send_spans(&self) {
        const SPAN: &str = "__nebulaSpan";
        if !self.has_background {
            return;
        }
        let dock_scale = self.window.scale_factor();
        // The panes are zoomed and the dock is not, so their pixels differ in size.
        let pane_scale = dock_scale * self.zoom;
        let width = f64::from(self.window.inner_size().width);
        let span = |bounds: &Rect, scale: f64| {
            let x = f64::from(bounds.position.to_physical::<i32>(dock_scale).x);
            json!({ "x": x / scale, "width": width / scale }).to_string()
        };
        let bounds = pane::rects(&self.window, self.dock_side(), self.panes.len());
        for (pane, (bounds, state)) in bounds.iter().zip(&self.states).enumerate() {
            let span = span(bounds, pane_scale);
            if self.is_news(state.view, SPAN, &span) {
                self.call_page(pane, SPAN, &span);
            }
        }
        if let Some(dock) = &self.dock {
            let span = span(&pane::dock_rect(&self.window, dock.side), dock_scale);
            if self.is_news(DOCK_VIEW, SPAN, &span) {
                dock.call(SPAN, &span);
            }
        }
        if let Some(cover) = &self.cover {
            let span = span(&self.pane_bounds(0, 1), dock_scale);
            if self.is_news(cover.number, SPAN, &span) {
                cover.call(SPAN, &span);
            }
        }
    }

    /// Shows the saved picture, or none. A picture can be megabytes, so it is read and prepared
    /// off the UI thread.
    fn send_background(&self, target: BackgroundTarget) {
        if !self.has_background {
            return self.show_background(target, "null");
        }
        let data_dir = self.data_dir.clone();
        let proxy = self.proxy.clone();
        let change = self.background_changes;
        thread::spawn(move || {
            let image = json!(background::load(&data_dir)).to_string();
            let _ = proxy.send_event(AppEvent::BackgroundLoaded {
                target,
                change,
                image,
            });
        });
    }

    fn show_background(&self, target: BackgroundTarget, image: &str) {
        let panes = match target {
            BackgroundTarget::Pane(view) => self.pane_of(view).map_or(0..0, |pane| pane..pane + 1),
            BackgroundTarget::Dock | BackgroundTarget::Cover => 0..0,
            BackgroundTarget::All => 0..self.panes.len(),
        };
        for pane in panes {
            self.call_page(pane, "__nebulaBackground", image);
        }
        if let (BackgroundTarget::Dock | BackgroundTarget::All, Some(dock)) = (target, &self.dock) {
            dock.call("__nebulaBackground", image);
        }
        if let (BackgroundTarget::Cover | BackgroundTarget::All, Some(cover)) =
            (target, &self.cover)
        {
            cover.call("__nebulaBackground", image);
        }
    }

    fn send_dock_blur(&self) {
        if let Some(dock) = &self.dock {
            dock.call(
                "__nebulaBlur",
                &background::blur(&self.data_dir).to_string(),
            );
        }
    }

    /// A picture can be megabytes, so it is written off the UI thread.
    fn change_background(
        &self,
        pane: usize,
        change: impl FnOnce(&Path) -> Result<(), String> + Send + 'static,
    ) {
        let (data_dir, proxy) = (self.data_dir.clone(), self.proxy.clone());
        self.saver.run(move || {
            let result = change(&data_dir);
            let _ = proxy.send_event(AppEvent::BackgroundSaved { pane, result });
        });
    }

    fn on_background_changed(&mut self) {
        self.has_background = background::is_wanted(&self.data_dir);
        self.background_changes = self.background_changes.wrapping_add(1);
        self.send_dock_blur();
        self.send_background(BackgroundTarget::All);
        self.resend_place();
    }

    fn on_resized(&mut self) {
        let is_minimized = self.window.is_minimized();
        if is_minimized != self.is_minimized {
            self.is_minimized = is_minimized;
            self.sync_weather();
        }
        // Minimizing also reports the window as no longer maximized, which it still is.
        if is_minimized {
            return;
        }
        let is_maximized = self.window.is_maximized();
        let has_changed = is_maximized != self.is_maximized;
        self.is_maximized = is_maximized;
        // It could not be made while the window was minimized.
        let next = self.next_cover.as_ref();
        if next.is_some_and(|next| !next.is_waiting && !next.has_failed) {
            self.make_cover(OPEN_RETRIES);
        }
        self.layout();
        self.remember_window();
        if !has_changed {
            return;
        }
        let script = pane::page_call("__nebulaMaximized", &is_maximized.to_string());
        let cover = self.cover.as_ref().map(|cover| &cover.view);
        let form = self.form.as_ref().map(|form| &form.view);
        for view in self.panes.iter().chain(cover).chain(form) {
            run_script(Some(view), &script);
        }
    }

    /// Child web views do not take keyboard focus back by themselves after Alt+Tab.
    fn focus_view(&self) {
        if let Some(cover) = &self.cover {
            let _ = cover.view.focus();
            return;
        }
        if let Some(form) = &self.form {
            let _ = form.view.focus();
            return;
        }
        let view = match (self.focused, &self.dock) {
            (Focused::Dock, Some(dock)) => Some(&dock.view),
            (Focused::Pane(pane), _) => self.panes.get(pane).or(self.panes.first()),
            (Focused::Dock, None) => self.panes.first(),
        };
        if let Some(view) = view {
            let _ = view.focus();
        }
    }

    fn pane_of(&self, view: u64) -> Option<usize> {
        self.states.iter().position(|state| state.view == view)
    }

    fn next_view(&mut self) -> u64 {
        self.last_view += 1;
        self.last_view
    }

    /// Where pane number `pane` goes when there are `count` of them.
    fn pane_bounds(&self, pane: usize, count: usize) -> Rect {
        pane::rects(&self.window, self.dock_side(), count)
            .into_iter()
            .nth(pane)
            .unwrap_or_default()
    }

    /// Prepares the scripts of a new client in pane number `pane` off the UI thread. Vencord is read
    /// and checked for it, and the last copy of its data may still be on its way to the disk.
    fn prepare_scripts(
        &self,
        pane: usize,
        event: impl FnOnce(Vec<String>) -> AppEvent + Send + 'static,
    ) {
        let data_dir = self.data_dir.clone();
        let writer = self.vencord_writer.clone();
        let is_dock_open = self.dock.is_some();
        let proxy = self.proxy.clone();
        thread::spawn(move || {
            writer.flush();
            let profile = profile_dir(&data_dir, pane);
            let scripts = pane::page_scripts(&data_dir, &profile, is_dock_open);
            let _ = proxy.send_event(event(scripts));
        });
    }

    /// Puts a new view in place of the one in pane number `pane`.
    fn replace_pane(&mut self, pane: usize, view: WebView, state: PaneState) {
        self.show_all_panes();
        if self.hides_panes() {
            let _ = view.set_visible(false);
        }
        self.panes[pane] = view;
        self.states[pane] = state;
        self.focused = Focused::Pane(pane);
        self.layout();
        self.sync_badge();
    }

    /// Closes every client but the first, and forgets what they were doing.
    fn close_other_panes(&mut self) {
        self.show_all_panes();
        self.panes.truncate(1);
        self.contexts.truncate(1);
        self.states.truncate(1);
        if self.focused != Focused::Dock {
            self.focused = Focused::Pane(0);
        }
        self.sync_badge();
    }

    fn on_page_started(&mut self, view: u64) {
        // A page that is reloaded leaves full screen without saying so.
        if self
            .pane_of(view)
            .is_some_and(|pane| self.fullscreen_pane == Some(pane))
        {
            self.show_all_panes();
        }
        self.sent.borrow_mut().retain(|(sent, _), _| *sent != view);
        // Nor does it say that its video ended.
        if let Some(pane) = self.pane_of(view) {
            self.set_streaming(pane, false);
            self.states[pane].is_in_call = false;
        }
    }

    fn on_unread(&mut self, view: u64, count: u32) {
        if let Some(pane) = self.pane_of(view) {
            self.states[pane].unread = count;
            self.sync_badge();
        }
    }

    fn on_page(
        &mut self,
        view: u64,
        sender: PageSender,
        body: &str,
        control_flow: &mut ControlFlow,
    ) {
        // Messages can outlive the page that sent them, such as Discord's once setup is open.
        let Some(pane) = self.pane_of(view) else {
            return;
        };
        match PageMessage::parse(body) {
            Some(message) if self.hides_panes() && !message.works_while_locked() => {}
            // Nothing may be saved any more.
            Some(message)
                if self.is_wiped
                    && !matches!(
                        message,
                        PageMessage::Window(_) | PageMessage::Focus | PageMessage::ToggleFullscreen
                    ) => {}
            Some(message) if message.is_allowed_from(sender) => {
                self.on_message(pane, message, control_flow);
            }
            None if sender == PageSender::Discord && !self.is_in_setup && !self.hides_panes() => {
                flavor::on_message(self, pane, body, control_flow);
            }
            _ => {}
        }
    }

    /// Shows Nebula's own page instead of the browser's, which has no way to move or close the
    /// window. It asks for the page that failed again once Discord can be reached.
    fn on_page_failed(&mut self, view: u64, url: String) {
        let Some(pane) = self.pane_of(view).filter(|_| links::is_discord(&url)) else {
            return;
        };
        let page = pane::offline_page(
            background_color(&self.data_dir),
            pane > 0,
            &self.edges(pane),
        );
        match self.panes[pane].load_html(&page) {
            Ok(()) => self.states[pane].failed_url = Some(url),
            Err(e) => eprintln!("could not show the offline page: {e}"),
        }
    }

    fn retry_page(&mut self, pane: usize) {
        if let Some(url) = self.states[pane].failed_url.take() {
            self.open_in_pane(pane, &url);
        }
    }

    fn runs_client(&self, pane: usize) -> bool {
        self.panes[pane]
            .url()
            .is_ok_and(|url| links::is_running_client(&url))
    }

    fn open_in_pane(&self, pane: usize, url: &str) {
        if let Err(e) = self.panes[pane].load_url(url) {
            eprintln!("could not open a page: {e}");
        }
    }

    fn covers_screen(&self) -> bool {
        self.is_fullscreen || self.fullscreen_pane.is_some()
    }

    fn start_resize(&self, edge: ResizeDirection) {
        if !self.window.is_maximized() && !self.covers_screen() {
            let _ = self.window.drag_resize_window(edge);
        }
    }

    fn on_event(&mut self, event: AppEvent, control_flow: &mut ControlFlow) {
        match event {
            AppEvent::Page { view, sender, body } => {
                self.on_page(view, sender, &body, control_flow);
            }
            AppEvent::PageStarted { view } => self.on_page_started(view),
            AppEvent::Unread { view, count } => self.on_unread(view, count),
            AppEvent::PageFailed { view, url } => self.on_page_failed(view, url),
            AppEvent::OpenInPane { view, url } => {
                // Loading a page would end a call, which a middle click on a channel must not do.
                if let Some(pane) = self.pane_of(view).filter(|pane| !self.runs_client(*pane)) {
                    self.open_in_pane(pane, &url);
                }
            }
            AppEvent::DockReady => self.fill_dock(),
            // Nothing in the dock can be used then, so the keyboard goes back to the PIN.
            AppEvent::DockFocused if self.is_covered() => self.focus_view(),
            AppEvent::DockFocused => self.focused = Focused::Dock,
            AppEvent::DockResize(edge) => self.start_resize(edge),
            AppEvent::DockFullscreen => self.toggle_fullscreen(),
            AppEvent::Weather { report, choice } => {
                if !self.weather.is_current(choice) {
                    return;
                }
                if let Some(dock) = &self.dock {
                    dock.call("__nebulaWeather", &report);
                }
                self.dock_weather = Some(report);
            }
            AppEvent::NotesSaved(saved) => {
                if let Some(dock) = &self.dock {
                    dock.send_notes_saved(&saved);
                }
            }
            AppEvent::CardsWanted => self.send_dock_cards(),
            AppEvent::TimerDue(end) => {
                if let Some(dock) = &self.dock {
                    dock.call("__nebulaTimerDue", &end.to_string());
                }
            }
            AppEvent::Chime => {
                if let Some(dock) = &self.dock {
                    dock.call("__nebulaChime", "");
                }
            }
            AppEvent::BackgroundSaved { pane, result } => match result {
                Ok(()) => {
                    if !self.is_in_setup {
                        self.on_background_changed();
                    }
                    siblings::tell(News::Background);
                }
                Err(e) => self.call_page(pane, "__nebulaBackgroundError", &js_string(&e)),
            },
            AppEvent::BackgroundLoaded {
                target,
                change,
                image,
            } => {
                // A newer picture is already on its way to every view.
                if change == self.background_changes {
                    self.show_background(target, &image);
                }
            }
            AppEvent::ShowWindow => self.show_window(),
            AppEvent::SecondStart => {
                let must_show = self.is_in_setup || self.is_wiped || !self.window.is_visible();
                if must_show {
                    self.show_window();
                }
                instance::answer(must_show);
            }
            AppEvent::NewWindow => self.open_window(),
            // Said beside the clock, where there is one icon for all windows.
            AppEvent::Quit => {
                siblings::tell(News::Quit);
                self.quit(control_flow);
            }
            AppEvent::News(news) => self.on_news(news, control_flow),
            AppEvent::TaskbarCreated => self.sync_tray(),
            AppEvent::TaskbarButtonCreated => self.draw_badge(),
            AppEvent::ForegroundChanged => self.on_foreground_changed(),
            AppEvent::StillInBackground { switch } => {
                let is_streaming = self.states.iter().any(|state| state.is_streaming);
                if !self.is_foreground && switch == self.foreground_switches && !is_streaming {
                    self.set_low_memory(true);
                }
            }
            AppEvent::TrimCheck => self.on_trim_check(None),
            AppEvent::MemoryMeasured { used, windows } => {
                self.on_trim_check(Some((used, windows)));
            }
            AppEvent::Trimmed(trims) => {
                // In the background it stays low, as it would be soon anyway. Video is the exception.
                let is_streaming = self.states.iter().any(|state| state.is_streaming);
                if (self.is_foreground || is_streaming) && trims == self.trims.trims() {
                    self.set_low_memory(false);
                }
            }
            AppEvent::Lookup(id) => self.call_page(0, "__nebulaLookup", &js_string(&id)),
            AppEvent::SaveAvatar(avatar) => self.save_avatar(avatar),
            AppEvent::AvatarSaved { id, result } => {
                let status = match result {
                    Ok(true) => json!({ "id": id, "done": "Saved" }),
                    Ok(false) => json!({ "id": id }),
                    Err(e) => json!({ "id": id, "error": e }),
                };
                if let Some(dock) = &self.dock {
                    dock.call("__nebulaAvatarSaved", &status.to_string());
                }
            }
            AppEvent::PlacesFound { view, answer } => {
                self.call_view(view, "__nebulaPlaces", &answer);
            }
            AppEvent::FontsFound { view, names } => {
                self.call_view(view, "__nebulaFonts", &json!(names).to_string());
            }
            AppEvent::Exported { view, result } => {
                self.is_moving_data = false;
                let status = match result {
                    Ok(true) => json!({ "done": "Exported." }),
                    Ok(false) => json!({}),
                    Err(e) => json!({ "error": e }),
                };
                self.call_view(view, "__nebulaData", &status.to_string());
            }
            AppEvent::BackupRead { view, result } => self.on_backup_read(view, result),
            AppEvent::BackupUnlocked { form, result } => self.on_backup_unlocked(form, result),
            AppEvent::Restored { view, result } => self.on_restored(view, result),
            AppEvent::Form { form, body } => self.on_form(form, &body, control_flow),
            AppEvent::AccountsChanged { form, result } => self.on_accounts_changed(form, result),
            AppEvent::AccountFound { form, result } => self.on_account_found(form, result),
            AppEvent::SaveFailed(error) => self.on_save_failed(&error),
            AppEvent::SignOut { view } => self.sign_out(view),
            AppEvent::BrowserCleared { clear, result } => self.on_browser_cleared(clear, result),
            AppEvent::LoginReady { view, scripts } => self.open_login(view, &scripts),
            AppEvent::SplitReady {
                scripts,
                retries_left,
            } => self.split(scripts, retries_left),
            AppEvent::UpdateChecked { view, result } => self.on_update_checked(view, result),
            AppEvent::UpdateProgress(percent) => {
                let pane = self.update_pane();
                self.call_page(pane, "__nebulaUpdateProgress", &percent.to_string());
            }
            AppEvent::UpdateDownloaded => self.prepare_update(),
            AppEvent::InstallUpdate => self.install_update(control_flow),
            AppEvent::UpdateInstalled(installed) => {
                self.update.is_downloading = false;
                self.start_update(installed, control_flow);
            }
            AppEvent::UpdateFailed(error) => {
                self.update.is_downloading = false;
                if self.update.is_wanted {
                    self.show_update_error(&error);
                }
            }
            AppEvent::WipeCommand { form, result } => self.on_wipe_command(form, result),
            AppEvent::SetupFinished(result) => self.on_setup_finished(result, control_flow),
            AppEvent::Cover { cover, body } => self.on_cover(cover, &body, control_flow),
            AppEvent::PinChecked { cover, result } => self.on_pin_checked(cover, result),
            AppEvent::PinSaved { cover, result } => self.on_pin_saved(cover, result),
            AppEvent::RetryCover { retries_left } => self.make_cover(retries_left),
        }
    }

    fn on_message(&mut self, pane: usize, message: PageMessage, control_flow: &mut ControlFlow) {
        // The setup page only gets window controls, place search and its own two messages.
        if self.is_in_setup {
            match message {
                PageMessage::Window(command) => self.on_window_command(command, control_flow),
                PageMessage::SetupFinish(choices) => self.finish_setup(choices),
                PageMessage::SetupClose => self.close_setup(control_flow),
                PageMessage::PlaceSearch(request) => self.search_places(pane, request),
                _ => {}
            }
            return;
        }

        let data_dir = self.data_dir.as_path();
        match message {
            PageMessage::Window(command) => self.on_window_command(command, control_flow),
            PageMessage::AppReady => self.on_page_ready(pane),
            PageMessage::Focus => self.focused = Focused::Pane(pane),
            PageMessage::Retry => self.retry_page(pane),
            PageMessage::Split => self.start_split(),
            PageMessage::Unsplit => self.unsplit(pane),
            PageMessage::NewWindow => {
                if self.new_windows.allows(Instant::now()) {
                    self.open_window();
                }
            }
            PageMessage::UpdateAnswer(wants_update) => {
                self.answer_update(pane, wants_update);
            }
            PageMessage::Theme(id) => {
                if themes::can_select(id, data_dir) {
                    report("the theme", themes::save_theme(data_dir, id));
                    self.sync_other_panes(pane);
                }
            }
            PageMessage::CustomTheme(json) => {
                if let Some(colors) = themes::parse_custom(json) {
                    report("the custom theme", themes::save_custom(data_dir, &colors));
                }
            }
            PageMessage::Palette(json) => {
                if let Some(palette) = themes::parse_palette(json) {
                    if let Some(dock) = &self.dock {
                        dock.call("__nebulaPalette", &palette);
                    }
                    self.dock_palette = Some(palette);
                }
            }
            PageMessage::Glass(is_on) => {
                report(
                    "the glass setting",
                    prefs::set_switch(data_dir, prefs::GLASS_KEY, is_on),
                );
                self.sync_other_panes(pane);
            }
            PageMessage::GlassLook(look) => {
                report("the glass look", prefs::save_glass_look(data_dir, look));
                self.sync_other_panes(pane);
            }
            PageMessage::WallSides(is_on) => {
                report(
                    "the background setting",
                    prefs::set_switch(data_dir, prefs::WALL_SIDES_KEY, is_on),
                );
                self.sync_other_panes(pane);
            }
            PageMessage::Throttle(is_on) => {
                report(
                    "the power setting",
                    prefs::set_switch(data_dir, prefs::THROTTLE_KEY, is_on),
                );
                self.sync_other_panes(pane);
                self.send_dock_idle();
            }
            PageMessage::Performance(is_on) => self.set_performance(is_on),
            PageMessage::Zoom(percent) => {
                report(
                    "the zoom",
                    userdata::set_later(data_dir, prefs::ZOOM_KEY, &percent.to_string()),
                );
                self.zoom = f64::from(percent) / 100.0;
                for pane in 0..self.panes.len() {
                    self.zoom_pane(pane);
                }
                self.resend_place();
                self.sync_other_panes(pane);
            }
            PageMessage::OnTop(is_on) => {
                report(
                    "the always on top setting",
                    prefs::set_switch(data_dir, prefs::ON_TOP_KEY, is_on),
                );
                self.set_on_top(is_on);
                self.sync_other_panes(pane);
            }
            PageMessage::CloseToTray(is_on) => {
                report(
                    "the tray setting",
                    prefs::set_switch(data_dir, prefs::CLOSE_TO_TRAY_KEY, is_on),
                );
                self.sync_tray();
                self.sync_other_panes(pane);
            }
            PageMessage::Badge(is_on) => {
                report(
                    "the badge setting",
                    prefs::set_switch(data_dir, prefs::BADGE_KEY, is_on),
                );
                self.sync_badge();
                self.sync_other_panes(pane);
            }
            PageMessage::PageFullscreen(true) => {
                self.set_fullscreen(self.is_fullscreen, Some(pane))
            }
            PageMessage::PageFullscreen(false) => {
                if self.fullscreen_pane == Some(pane) {
                    self.show_all_panes();
                }
            }
            PageMessage::Streaming(is_on) => self.set_streaming(pane, is_on),
            PageMessage::Call(is_on) => {
                self.states[pane].is_in_call = is_on;
                if is_on && self.is_foreground {
                    self.set_low_memory(false);
                }
            }
            PageMessage::ToggleFullscreen => self.toggle_fullscreen(),
            PageMessage::ClockHours(hours) => {
                report(
                    "the clock setting",
                    userdata::set_later(data_dir, prefs::CLOCK_HOURS_KEY, hours),
                );
                self.send_dock_units();
                self.sync_other_panes(pane);
            }
            PageMessage::TempUnit(unit) => {
                report(
                    "the temperature setting",
                    userdata::set_later(data_dir, prefs::TEMP_UNIT_KEY, unit),
                );
                self.send_dock_units();
                self.sync_other_panes(pane);
            }
            PageMessage::Startup(is_on) => {
                let result = startup::set_enabled(is_on);
                self.sync_other_panes(pane);
                if let Err(e) = result {
                    // Puts the switch back.
                    self.sync_pane(pane);
                    show_error(format!(
                        "Nebula could not change whether it starts with Windows: {e}"
                    ));
                }
            }
            PageMessage::UpdateCheck => self.check_for_update(pane),
            PageMessage::Cursor(id) => {
                if let Some(id) = prefs::known_cursor(id) {
                    report(
                        "the cursor",
                        userdata::set_later(data_dir, prefs::CURSOR_KEY, id),
                    );
                    if let Some(dock) = &self.dock {
                        dock.send_cursor(data_dir);
                    }
                    self.sync_other_panes(pane);
                }
            }
            PageMessage::CursorPicture(picture) => {
                report(
                    "the cursor picture",
                    prefs::save_cursor_picture(data_dir, picture),
                );
                if let Some(dock) = &self.dock {
                    dock.send_cursor(data_dir);
                }
                self.sync_other_panes(pane);
            }
            PageMessage::FontList => {
                // Looked up each time, as one may have been installed since.
                let view = self.states[pane].view;
                let proxy = self.proxy.clone();
                thread::spawn(move || {
                    let names = fonts::installed();
                    let _ = proxy.send_event(AppEvent::FontsFound { view, names });
                });
            }
            PageMessage::Font(id) => {
                report(
                    "the font",
                    userdata::set_later(data_dir, prefs::FONT_KEY, id),
                );
                if let Some(dock) = &self.dock {
                    dock.call("__nebulaSetFont", &js_string(id));
                }
                self.sync_other_panes(pane);
            }
            PageMessage::HomeLogo(is_on) => {
                report(
                    "the home logo",
                    prefs::set_switch(data_dir, prefs::HOME_LOGO_KEY, is_on),
                );
                self.sync_other_panes(pane);
            }
            PageMessage::HomePicture(picture) => {
                report(
                    "the home picture",
                    prefs::save_home_picture(data_dir, picture),
                );
                self.sync_other_panes(pane);
            }
            PageMessage::HomeColor(id) => {
                if let Some(id) = prefs::known_home_color(id) {
                    report(
                        "the home colour",
                        userdata::set_later(data_dir, prefs::HOME_COLOR_KEY, id),
                    );
                    self.sync_other_panes(pane);
                }
            }
            PageMessage::Dock(is_on) => self.set_dock(pane, is_on),
            PageMessage::DockSide(side) => {
                report(
                    "the dock's side",
                    userdata::set_later(data_dir, dock::SIDE_KEY, side.id()),
                );
                self.move_dock(side);
                self.sync_other_panes(pane);
            }
            PageMessage::HiddenWidgets(list) => {
                if let Some(hidden) = dock::parse_hidden(list) {
                    report("the widgets", dock::save_hidden(data_dir, &hidden));
                    if let Some(dock) = &self.dock {
                        dock.call("__nebulaSetHidden", &json!(hidden).to_string());
                    }
                    self.sync_weather();
                    self.sync_other_panes(pane);
                }
            }
            PageMessage::BackgroundGet => {
                if self.has_background {
                    self.send_background(BackgroundTarget::Pane(self.states[pane].view));
                    self.resend_place();
                }
            }
            PageMessage::BackgroundSet(image) => {
                let image = image.to_owned();
                self.change_background(pane, move |dir| background::save(dir, &image));
            }
            PageMessage::BackgroundClear => self.change_background(pane, |dir| {
                background::remove(dir)
                    .map_err(|e| format!("The picture could not be removed: {e}"))
            }),
            PageMessage::BackgroundBlur(text) => {
                if let Some(blur) = background::parse_blur(text) {
                    let blur = blur.to_string();
                    report(
                        "the background blur",
                        userdata::set_later(data_dir, background::BLUR_KEY, &blur),
                    );
                    if let Some(dock) = &self.dock {
                        dock.call("__nebulaBlur", &blur);
                    }
                    self.sync_other_panes(pane);
                }
            }
            PageMessage::LookupResult(json) => {
                if let (0, Some(dock), Some(result)) =
                    (pane, &self.dock, lookup::clean_result(json))
                {
                    dock.call("__nebulaLookupResult", &result);
                }
            }
            PageMessage::PlaceSearch(request) => self.search_places(pane, request),
            PageMessage::WeatherPlace(choice) => {
                let place = Place::parse(choice);
                if place.is_some() || choice == "auto" {
                    report(
                        "the weather location",
                        places::save(data_dir, places::WEATHER_KEY, place.as_ref()),
                    );
                    self.use_weather_place(place);
                    siblings::tell(News::WeatherPlace);
                    self.sync_other_panes(pane);
                }
            }
            PageMessage::ClockPlace(choice) => {
                let place = Place::parse(choice);
                if place.is_some() || choice == "auto" {
                    report(
                        "the clock location",
                        places::save(data_dir, places::CLOCK_KEY, place.as_ref()),
                    );
                    if let Some(dock) = &self.dock {
                        dock.call("__nebulaClock", &dock::clock_json(data_dir).to_string());
                    }
                    self.sync_other_panes(pane);
                }
            }
            PageMessage::Export => self.ask_to_export(pane),
            PageMessage::Import => self.choose_backup(pane),
            PageMessage::Profile(json) => {
                if pane == 0 {
                    if let Some(profile) = dock::clean_profile(json) {
                        if let Some(dock) = &self.dock {
                            dock.call("__nebulaProfile", &profile);
                        }
                        self.dock_profile = Some(profile);
                    }
                }
            }
            PageMessage::Account(request) => self.on_account(pane, request),
            PageMessage::VencordData(copy) => self.save_vencord_data(pane, copy),
            PageMessage::VencordCopy => {
                self.vencord_writer.flush();
                let copy = vencord_data::for_page(&profile_dir(&self.data_dir, pane));
                self.call_page(pane, "__nebulaVencordCopy", &copy.to_string());
            }
            PageMessage::Lock => self.lock(),
            PageMessage::LockSetup(mode) => self.set_up_lock(mode),
            PageMessage::WipeAll => self.ask(pane, Task::Wipe),
            PageMessage::SetupRestart => self.ask(pane, Task::RestartSetup),
            PageMessage::SetupFinish(_) | PageMessage::SetupClose => {}
        }
    }

    fn on_window_command(&mut self, command: WindowCommand, control_flow: &mut ControlFlow) {
        match command {
            WindowCommand::Drag => {
                if !self.covers_screen() {
                    let _ = self.window.drag_window();
                }
            }
            WindowCommand::Minimize => self.window.set_minimized(true),
            WindowCommand::Maximize if self.covers_screen() => self.leave_fullscreen(),
            WindowCommand::Maximize => self.window.set_maximized(!self.window.is_maximized()),
            WindowCommand::Close => self.close(control_flow),
            WindowCommand::Resize(edge) => self.start_resize(edge),
        }
    }

    fn on_page_ready(&mut self, pane: usize) {
        updater::on_page_ready(&self.data_dir);
        // Nebula may have been sent to the back before the page could be told.
        self.on_foreground_changed();
        if pane == 0 {
            self.is_page_ready = true;
        }
        if pane == self.update_pane() {
            self.show_update_prompt();
        }
        // The login page asks for the login before it reports ready. Any other page never may.
        self.states[pane].login.take_if(|login| login.is_open);
        self.sync_pane(pane);
    }

    /// Sends the saved settings again, so reloads and splits see this session's changes.
    fn sync_pane(&self, pane: usize) {
        let settings = prefs::page_settings(&self.data_dir, self.dock.is_some());
        self.call_page(pane, "__nebulaApply", &settings.to_string());
        self.call_page(pane, "__nebulaMaximized", &self.is_maximized.to_string());
        self.call_page(pane, "__nebulaLocked", &self.is_locked().to_string());
        self.call_page(pane, "__nebulaEdges", &self.edges(pane).to_string());
        self.send_foreground(pane);
    }

    /// Calls one of the page's `window.__nebula*` functions with a JSON argument.
    pub fn call_page(&self, pane: usize, function: &str, argument: &str) {
        run_script(self.panes.get(pane), &pane::page_call(function, argument));
    }

    /// The same for an answer that took a while, by when the page may be gone.
    fn call_view(&self, view: u64, function: &str, argument: &str) {
        if let Some(pane) = self.pane_of(view) {
            self.call_page(pane, function, argument);
        }
    }

    fn send_foreground(&self, pane: usize) {
        self.call_page(pane, "__nebulaForeground", &self.is_foreground.to_string());
    }

    fn on_foreground_changed(&mut self) {
        // Discord may still have been opening a window when Nebula was locked.
        if self.is_locked() {
            popups::hide(&self.browsers());
        }
        // Hiding and minimizing the window end up here too.
        self.sync_weather();
        let dock_view = self.dock.as_ref().map(|dock| &dock.view);
        let browsers: Vec<u32> = self
            .panes
            .iter()
            .chain(dock_view)
            .filter_map(pane::browser_process)
            .collect();
        let is_foreground = foreground::is_foreground(&browsers);
        if is_foreground == self.is_foreground {
            return;
        }
        self.is_foreground = is_foreground;
        self.foreground_switches = self.foreground_switches.wrapping_add(1);
        if is_foreground {
            self.set_low_memory(false);
        } else {
            self.free_memory_later();
        }
        for pane in 0..self.panes.len() {
            self.send_foreground(pane);
        }
        self.send_dock_idle();
    }

    /// Gives memory back if Nebula is still in the background, and shows no video, by then.
    fn free_memory_later(&self) {
        let switch = self.foreground_switches;
        let is_hidden = self.window.is_minimized() || !self.window.is_visible();
        let delay = if is_hidden && !self.is_in_call() {
            HIDDEN_LOW_MEMORY_DELAY
        } else {
            LOW_MEMORY_DELAY
        };
        self.send_later(delay, AppEvent::StillInBackground { switch });
    }

    fn is_in_call(&self) -> bool {
        self.states.iter().any(|state| state.is_in_call)
    }

    /// Whether a call or a stream is running.
    fn is_live(&self) -> bool {
        self.is_in_call() || self.states.iter().any(|state| state.is_streaming)
    }

    /// The browser of each profile that has an open client.
    fn browsers(&self) -> Vec<u32> {
        let mut browsers: Vec<u32> = self
            .panes
            .iter()
            .filter_map(pane::browser_process)
            .collect();
        browsers.dedup();
        browsers
    }

    /// Gives memory back every now and then, in front and during calls too. `measured` is how much
    /// is in use, and by how many windows, once that was asked for.
    fn on_trim_check(&mut self, measured: Option<(u64, u32)>) {
        let status = trim::Status {
            now: Instant::now(),
            idle: foreground::idle_time(),
            is_foreground: self.is_foreground,
            is_live: self.is_live(),
        };
        let step = match measured {
            Some((used, windows)) => self.trims.on_measured(&status, used, windows),
            None => self.trims.check(&status),
        };
        match step {
            trim::Step::Look(delay) => self.send_later(delay, AppEvent::TrimCheck),
            trim::Step::Measure => {
                let _ = self.memory_jobs.send(self.browsers());
            }
            trim::Step::Trim(time) => {
                // Memory is only let go of on the way to low, and in the background it is there
                // already.
                self.set_low_memory(false);
                self.set_low_memory(true);
                self.send_later(time, AppEvent::Trimmed(self.trims.trims()));
                self.send_later(status.look_every(), AppEvent::TrimCheck);
            }
        }
    }

    /// Staying low makes the browser drop what live video is about to need again, so with video on
    /// memory is only given back in short goes.
    fn set_streaming(&mut self, pane: usize, is_on: bool) {
        if self.states[pane].is_streaming == is_on {
            return;
        }
        self.states[pane].is_streaming = is_on;
        if is_on {
            self.set_low_memory(false);
        }
        if self.is_foreground {
            return;
        }
        if !is_on {
            self.free_memory_later();
        }
    }

    fn set_low_memory(&self, is_low: bool) {
        let dock_view = self.dock.as_ref().map(|dock| &dock.view);
        for view in self.panes.iter().chain(dock_view) {
            pane::set_low_memory(view, is_low);
        }
    }

    /// Weather is only fetched while its card can be seen.
    fn sync_weather(&mut self) {
        let is_visible = self.dock.is_some()
            && self.fullscreen_pane.is_none()
            && !self.is_covered()
            && self.window.is_visible()
            && !self.window.is_minimized()
            && !dock::hidden(&self.data_dir).contains(&dock::WEATHER_CARD);
        self.weather.set_visible(is_visible, &self.proxy);
    }

    fn save_avatar(&self, avatar: Avatar) {
        let owner = self.window_handle();
        let proxy = self.proxy.clone();
        thread::spawn(move || {
            let kind = dialogs::FileKind {
                name: "Picture",
                extension: avatar.extension(),
            };
            let result = match dialogs::save_file(owner, kind, &avatar.file_name()) {
                Ok(Some(file)) => avatar.download(&file).map(|()| true),
                Ok(None) => Ok(false),
                Err(e) => Err(e),
            };
            let id = avatar.id();
            let _ = proxy.send_event(AppEvent::AvatarSaved { id, result });
        });
    }

    fn use_weather_place(&mut self, place: Option<Place>) {
        self.dock_weather = None;
        if let Some(dock) = &self.dock {
            dock.call("__nebulaWeather", "null");
        }
        self.weather.set_place(place);
    }

    fn window_handle(&self) -> isize {
        self.window.hwnd()
    }

    /// Exports at once if there are no accounts to lock.
    fn ask_to_export(&mut self, pane: usize) {
        if self.is_moving_data {
            return;
        }
        // Accounts that cannot be read right now can still be left out.
        let has_accounts =
            accounts::list(&self.accounts_file).map_or(true, |accounts| !accounts.is_empty());
        if has_accounts {
            self.ask(pane, Task::Export);
        } else if self.questions.allows(Instant::now()) {
            self.export(pane, None);
        }
    }

    /// Accounts are left out without a password.
    fn export(&mut self, pane: usize, password: Option<Secret>) {
        if std::mem::replace(&mut self.is_moving_data, true) {
            return;
        }
        let owner = self.window_handle();
        let data_dir = self.data_dir.clone();
        let accounts_file = self.accounts_file.clone();
        let view = self.states[pane].view;
        let proxy = self.proxy.clone();
        let saver = self.saver.clone();
        thread::spawn(move || {
            let save = |file: &Path| {
                let Some(password) = &password else {
                    return backup::export(&data_dir, file, &[], "");
                };
                let accounts = accounts::load(&accounts_file)
                    .map_err(|e| format!("Could not read the saved accounts: {e}"))?;
                backup::export(&data_dir, file, &accounts, password)
            };
            let result = match dialogs::save_file(owner, dialogs::EXPORT, EXPORT_NAME) {
                Ok(Some(file)) => {
                    saver.flush();
                    save(&file).map(|()| true)
                }
                Ok(None) => Ok(false),
                Err(e) => Err(e),
            };
            let _ = proxy.send_event(AppEvent::Exported { view, result });
        });
    }

    fn choose_backup(&mut self, pane: usize) {
        if self.is_moving_data || !self.questions.allows(Instant::now()) {
            return;
        }
        self.is_moving_data = true;
        let owner = self.window_handle();
        let view = self.states[pane].view;
        let proxy = self.proxy.clone();
        thread::spawn(move || {
            let result = dialogs::open_file(owner, dialogs::EXPORT)
                .and_then(|file| file.map(|file| backup::read(&file)).transpose());
            let _ = proxy.send_event(AppEvent::BackupRead { view, result });
        });
    }

    fn on_backup_read(&mut self, view: u64, result: Result<Option<Backup>, String>) {
        self.is_moving_data = false;
        let Some(pane) = self.pane_of(view).filter(|_| !self.is_in_setup) else {
            return;
        };
        let status = match result {
            Ok(Some(_)) if self.hides_panes() => {
                json!({ "error": "Nebula was busy or locked. Choose the file again." })
            }
            Ok(Some(backup)) if backup.has_accounts() => {
                return self.open_form(pane, Task::Import(Arc::new(backup)));
            }
            Ok(Some(backup)) => return self.restore(pane, Arc::new(backup), Vec::new(), 0),
            Ok(None) => json!({}),
            Err(e) => json!({ "error": e }),
        };
        self.call_page(pane, "__nebulaData", &status.to_string());
    }

    fn on_backup_unlocked(
        &mut self,
        number: u64,
        result: Result<(Vec<accounts::Account>, usize), String>,
    ) {
        let Some(form) = self.form.as_mut().filter(|form| form.number == number) else {
            return;
        };
        let Task::Import(backup) = &form.task else {
            return;
        };
        match result {
            Ok((accounts, damaged)) => {
                let (pane, backup) = (form.pane, backup.clone());
                self.close_form();
                self.restore(pane, backup, accounts, damaged);
            }
            Err(e) => form.fail(&e),
        }
    }

    /// Applies a backup straight away. Accounts are added to the ones already saved. `damaged` is
    /// how many more were in the file.
    fn restore(
        &mut self,
        pane: usize,
        backup: Arc<Backup>,
        accounts: Vec<accounts::Account>,
        damaged: usize,
    ) {
        if std::mem::replace(&mut self.is_moving_data, true) {
            return;
        }
        // Closed first, or it could still save its old notes and timer over the imported ones.
        // Opened again at the end, it starts with everything that was imported.
        self.close_dock();
        let data_dir = self.data_dir.clone();
        let accounts_file = self.accounts_file.clone();
        let view = self.states[pane].view;
        let proxy = self.proxy.clone();
        thread::spawn(move || {
            let result = backup.restore_settings(&data_dir).and_then(|()| {
                let mut merged = accounts::Merged::default();
                if !accounts.is_empty() {
                    accounts::update(&accounts_file, |list| {
                        merged = accounts::merge(list, &accounts);
                        Ok(())
                    })
                    .map_err(|e| format!("Settings were imported, but not the accounts: {e}"))?;
                }
                merged.refused += damaged;
                Ok(merged)
            });
            let _ = proxy.send_event(AppEvent::Restored { view, result });
        });
    }

    fn on_restored(&mut self, view: u64, result: Result<accounts::Merged, String>) {
        self.is_moving_data = false;
        // Setup was opened meanwhile, and starts from the settings as they are.
        if self.is_in_setup {
            return;
        }
        self.zoom = saved_zoom(&self.data_dir);
        self.set_on_top(prefs::on_top(&self.data_dir));
        self.sync_tray();
        self.sync_badge();
        self.use_weather_place(places::saved(&self.data_dir, places::WEATHER_KEY));
        self.sync_dock();
        // The backup may have switched full performance, which hides the picture.
        self.on_background_changed();
        for pane in 0..self.panes.len() {
            self.zoom_pane(pane);
            self.sync_pane(pane);
        }
        for news in [
            News::Settings,
            News::Background,
            News::WeatherPlace,
            News::Cards,
        ] {
            siblings::tell(news);
        }
        let status = match result {
            Ok(merged) => json!({ "done": merged.text() }),
            Err(e) => json!({ "error": e }),
        };
        self.call_view(view, "__nebulaData", &status.to_string());
    }

    /// Also reaches the panes of every other window.
    fn sync_other_panes(&self, source: usize) {
        siblings::tell(News::Settings);
        for pane in (0..self.panes.len()).filter(|pane| *pane != source) {
            self.sync_pane(pane);
        }
    }

    fn open_window(&self) {
        if self.is_in_setup || self.is_wiped {
            return;
        }
        if let Err(e) = setup::open_window() {
            show_error(format!("Nebula could not open another window: {e}"));
        }
    }

    /// Takes over what another window saved. Nothing here may tell the others in turn.
    fn on_news(&mut self, news: News, control_flow: &mut ControlFlow) {
        if matches!(news, News::Quit | News::SignOut) {
            return self.quit(control_flow);
        }
        if self.is_in_setup || self.is_wiped {
            return;
        }
        match news {
            News::Settings => {
                let data_dir = self.data_dir.clone();
                userdata::read_once(&data_dir, || self.load_settings());
            }
            News::Background => self.on_background_changed(),
            News::WeatherPlace => {
                self.use_weather_place(places::saved(&self.data_dir, places::WEATHER_KEY));
            }
            News::Cards => self.send_dock_cards(),
            News::Lock => {
                let has_pin = lock::is_set(&self.data_dir);
                self.take_lock_step(lock_state::on_lock(has_pin, self.shown()));
            }
            News::Unlock => {
                let is_visible = self.window.is_visible();
                let step = lock_state::on_unlock(is_visible, lock::is_any_unlocked(), self.shown());
                self.take_lock_step(step);
            }
            News::Quit | News::SignOut => {}
        }
    }

    fn load_settings(&mut self) {
        let zoom = saved_zoom(&self.data_dir);
        if zoom != self.zoom {
            self.zoom = zoom;
            for pane in 0..self.panes.len() {
                self.zoom_pane(pane);
            }
            self.resend_place();
        }
        let on_top = prefs::on_top(&self.data_dir);
        if on_top != self.window.is_always_on_top() {
            self.set_on_top(on_top);
        }
        self.sync_tray();
        self.sync_badge();
        self.sync_dock();
        self.move_dock(dock::side(&self.data_dir));
        self.send_dock_look();
        self.send_dock_units();
        self.send_dock_blur();
        self.send_dock_idle();
        self.sync_weather();
        for pane in 0..self.panes.len() {
            self.sync_pane(pane);
        }
        let has_pin = lock::is_set(&self.data_dir);
        self.take_lock_step(lock_state::on_settings(has_pin, self.shown()));
    }

    fn show_update_prompt(&self) {
        if let Some(offer) = &self.update.offer {
            let info = json!({
                "version": offer.version,
                "current": env!("CARGO_PKG_VERSION"),
                "notes": offer.notes,
            });
            self.call_page(self.update_pane(), "__nebulaUpdate", &info.to_string());
        }
    }

    /// Where the prompt about an update is shown.
    fn update_pane(&self) -> usize {
        let asker = self.update.view.and_then(|view| self.pane_of(view));
        asker.unwrap_or(0)
    }

    /// Always answered through `__nebulaUpdateStatus`, sooner or later.
    fn check_for_update(&self, pane: usize) {
        let update = &self.update;
        let status = match &update.offer {
            _ if !updater::IS_ENABLED => json!({ "state": "none" }),
            // Already on its way, and a check would have to wait for it.
            Some(offer) if update.is_downloading => found_status(offer),
            _ => {
                let view = Some(self.states[pane].view);
                if self.update_jobs.send(updater::Job::Check { view }).is_ok() {
                    return;
                }
                json!({ "state": "error" })
            }
        };
        self.call_page(pane, "__nebulaUpdateStatus", &status.to_string());
    }

    fn on_update_checked(&mut self, view: Option<u64>, result: Result<Option<Offer>, String>) {
        let status = match &result {
            Ok(Some(offer)) => found_status(offer),
            Ok(None) => json!({ "state": "none" }),
            Err(e) => {
                eprintln!("update check failed: {e}");
                // The page has a plainer text for this.
                json!({ "state": "error" })
            }
        };
        if let Some(pane) = view.and_then(|view| self.pane_of(view)) {
            self.call_page(pane, "__nebulaUpdateStatus", &status.to_string());
        }
        // A prompt that shows a download is left alone.
        let Some(offer) = result
            .ok()
            .flatten()
            .filter(|_| !self.update.is_downloading)
        else {
            return;
        };
        self.update.offer = Some(offer);
        self.update.view = view;
        // The first page may still be loading, and is told once it is ready.
        if self.is_page_ready || view.is_some() {
            self.show_update_prompt();
        }
    }

    fn answer_update(&mut self, pane: usize, is_wanted: bool) {
        self.update.is_wanted = is_wanted;
        if !is_wanted {
            // Do not ask again when the page reloads.
            self.update.offer = None;
            return;
        }
        self.update.view = Some(self.states[pane].view);
        if !self.update.is_downloading {
            if self.update.installed.is_some() {
                return self.prepare_update();
            }
            self.update.is_downloading = self.update_jobs.send(updater::Job::Download).is_ok();
            if !self.update.is_downloading {
                self.show_update_error("Nebula could not start the download. Start it again.");
            }
        }
    }

    pub fn send_dock_idle(&self) {
        if let Some(dock) = &self.dock {
            let is_idle = !self.is_foreground && prefs::throttle(&self.data_dir);
            dock.call("__nebulaIdle", &is_idle.to_string());
        }
    }

    fn send_dock_cards(&self) {
        let Some(dock) = &self.dock else { return };
        if self.saver.is_busy() {
            // What is saved now would undo what was just done in the dock.
            let proxy = self.proxy.clone();
            self.saver.run(move || {
                let _ = proxy.send_event(AppEvent::CardsWanted);
            });
            return;
        }
        dock.send_cards(&self.data_dir);
    }

    fn send_dock_look(&self) {
        if let Some(dock) = &self.dock {
            dock.send_cursor(&self.data_dir);
            let font = js_string(&prefs::font(&self.data_dir));
            dock.call("__nebulaSetFont", &font);
            let hidden = json!(dock::hidden(&self.data_dir));
            dock.call("__nebulaSetHidden", &hidden.to_string());
            let clock = dock::clock_json(&self.data_dir);
            dock.call("__nebulaClock", &clock.to_string());
        }
    }

    fn send_dock_units(&self) {
        if let Some(dock) = &self.dock {
            let units = prefs::units_json(&self.data_dir);
            dock.call("__nebulaUnits", &units.to_string());
        }
    }

    pub fn open_dock(&mut self) {
        self.show_all_panes();
        if self.dock.is_none() {
            let background = background_color(&self.data_dir);
            match Dock::open(
                &self.window,
                &self.data_dir,
                background,
                self.is_covered(),
                &self.saver,
                self.proxy.clone(),
            ) {
                Ok(dock) => self.dock = Some(dock),
                Err(e) => show_error(format!("Nebula could not open the dock: {e}")),
            }
        }
        self.sync_weather();
        self.layout();
    }

    fn move_dock(&mut self, side: dock::Side) {
        let Some(dock) = self.dock.as_mut().filter(|dock| dock.side != side) else {
            return;
        };
        dock.set_side(side);
        self.layout();
    }

    /// Opens or closes the dock, if it is not as the settings say.
    fn sync_dock(&mut self) {
        match (dock::is_wanted(&self.data_dir), self.dock.is_some()) {
            (true, false) => self.open_dock(),
            (false, true) => self.close_dock(),
            _ => {}
        }
    }

    fn set_dock(&mut self, source_pane: usize, is_on: bool) {
        report("the dock setting", dock::save(&self.data_dir, is_on));
        self.sync_dock();
        self.sync_other_panes(source_pane);
    }

    /// Leaves out every look, or puts the saved ones back. None of them is changed.
    fn set_performance(&mut self, is_on: bool) {
        report(
            "the performance setting",
            prefs::set_switch(&self.data_dir, prefs::PERFORMANCE_KEY, is_on),
        );
        self.sync_dock();
        self.on_background_changed();
        for pane in 0..self.panes.len() {
            self.sync_pane(pane);
        }
        siblings::tell(News::Settings);
        siblings::tell(News::Background);
    }

    pub fn close_dock(&mut self) {
        self.dock = None;
        self.saver.flush();
        if self.focused == Focused::Dock {
            self.focused = Focused::Pane(0);
        }
        self.sync_weather();
        self.layout();
    }

    fn fill_dock(&self) {
        let Some(dock) = &self.dock else { return };
        let replay = [
            ("__nebulaPalette", &self.dock_palette),
            ("__nebulaWeather", &self.dock_weather),
            ("__nebulaProfile", &self.dock_profile),
        ];
        for (function, value) in replay {
            if let Some(value) = value {
                dock.call(function, value);
            }
        }
        // Any of these may have changed while the page was loading.
        dock.call("__nebulaSetSide", &js_string(dock.side.id()));
        self.send_dock_cards();
        self.send_dock_look();
        dock.call("__nebulaLocked", &self.is_covered().to_string());
        self.send_dock_maximized();
        self.send_dock_units();
        self.send_dock_blur();
        self.send_background(BackgroundTarget::Dock);
        self.resend_place();
        self.send_dock_idle();
    }

    /// Opens a second client beside the first, unless there already is one.
    fn start_split(&mut self) {
        if self.is_splitting || self.panes.len() != 1 {
            return;
        }
        self.is_splitting = true;
        self.prepare_scripts(1, |scripts| AppEvent::SplitReady {
            scripts,
            retries_left: OPEN_RETRIES,
        });
    }

    fn split(&mut self, scripts: Vec<String>, retries_left: u32) {
        self.is_splitting = false;
        // Setup or the lock may have been opened meanwhile.
        if self.is_in_setup || self.hides_panes() || self.panes.len() != 1 {
            return;
        }
        self.show_all_panes();
        let view_number = self.next_view();
        let mut context = WebContext::new(Some(profile_dir(&self.data_dir, 1)));
        let built = pane::build_discord(
            &self.window,
            &mut context,
            &scripts,
            background_color(&self.data_dir),
            pane::Client {
                view: view_number,
                is_split: true,
                url: pane::DISCORD_URL,
            },
            self.proxy.clone(),
            self.pane_bounds(1, 2),
        );
        match built {
            Ok(view) => {
                let _ = view.focus();
                self.contexts.push(context);
                self.panes.push(view);
                self.states.push(PaneState::new(view_number));
                self.focused = Focused::Pane(1);
                self.zoom_pane(1);
                self.layout();
            }
            Err(_) if retries_left > 0 => {
                self.is_splitting = true;
                let retries_left = retries_left - 1;
                let event = AppEvent::SplitReady {
                    scripts,
                    retries_left,
                };
                self.send_later(OPEN_RETRY_DELAY, event);
            }
            Err(e) => show_error(format!("Nebula could not open a second client: {e}")),
        }
    }

    /// Closes the second client. Only that client may ask for it.
    fn unsplit(&mut self, pane: usize) {
        if pane == 0 || pane >= self.panes.len() {
            return;
        }
        self.close_other_panes();
        self.layout();
        self.focus_view();
        // The closed client may have been previewing a theme in the dock.
        self.sync_pane(0);
    }

    fn on_account(&mut self, pane: usize, request: accounts::Request) {
        match request {
            accounts::Request::List { email } => {
                self.states[pane].email = email;
                // Read again, as another running copy may have changed it.
                let error = match accounts::list(&self.accounts_file) {
                    Ok(list) => {
                        self.saved_accounts = list;
                        None
                    }
                    Err(e) => Some(format!("Could not read the saved accounts: {e}")),
                };
                self.send_accounts(pane, error.as_deref());
            }
            accounts::Request::Add => self.ask(pane, Task::AddAccount),
            accounts::Request::Remove { id } => {
                self.ask_about_account(pane, &id, Task::RemoveAccount);
            }
            accounts::Request::Switch { id } => {
                self.ask_about_account(pane, &id, Task::SwitchAccount);
            }
            accounts::Request::LoginPage => {
                let Some(view) = self.panes.get(pane) else {
                    return;
                };
                let is_login = view.url().is_ok_and(|url| links::is_login_page(&url));
                let login = self.states[pane]
                    .login
                    .take_if(|login| is_login && login.is_open);
                if let Some(PendingLogin { account, .. }) = login {
                    run_script(Some(view), &accounts::login_script(&account));
                }
            }
        }
    }

    fn ask_about_account(
        &mut self,
        pane: usize,
        id: &str,
        task: impl FnOnce(accounts::Entry) -> Task,
    ) {
        match self.saved_accounts.iter().find(|a| a.id == id).cloned() {
            Some(account) => self.ask(pane, task(account)),
            None => self.send_accounts(pane, Some("That account is no longer saved.")),
        }
    }

    fn send_accounts(&self, pane: usize, error: Option<&str>) {
        let Some(state) = self.states.get(pane) else {
            return;
        };
        let list = accounts::public_json(&self.saved_accounts, &state.email);
        let status = json!({ "accounts": list, "error": error });
        self.call_page(pane, "__nebulaSetAccounts", &status.to_string());
    }

    /// Signs out of the client in pane number `pane`. The login page opens once that is done.
    fn switch_account(&mut self, pane: usize, account: accounts::Account) {
        let Some(state) = self.states.get_mut(pane) else {
            return;
        };
        if let Some(login) = state.login.as_mut().filter(|login| !login.is_open) {
            // Another account was picked while the page was being signed out.
            login.account = account;
            return;
        }
        state.login = Some(PendingLogin {
            account,
            clear: None,
            is_open: false,
        });
        let number = state.view;
        self.call_page(pane, "__nebulaVencordStop", "");
        let proxy = self.proxy.clone();
        thread::spawn(move || {
            siblings::close_others();
            let _ = proxy.send_event(AppEvent::SignOut { view: number });
        });
    }

    /// Clears the login of the page that asked for another account.
    fn sign_out(&mut self, number: u64) {
        let Some(pane) = self.pane_of(number) else {
            return;
        };
        self.vencord_writer.flush();
        let clear = self.clear_browser(pane);
        if let Some(login) = &mut self.states[pane].login {
            login.clear = Some(clear);
        }
    }

    /// Starts to forget everything pane number `pane` keeps in its profile, the login included.
    /// `AppEvent::BrowserCleared` tells when that is done, by the number this returns.
    fn clear_browser(&mut self, pane: usize) -> u64 {
        // Any number that was not used before will do.
        let clear = self.next_view();
        let proxy = self.proxy.clone();
        let done = move |result: wry::Result<()>| {
            let result = result.map_err(|e| e.to_string());
            let _ = proxy.send_event(AppEvent::BrowserCleared { clear, result });
        };
        let (delay, error) = match self.panes[pane].clear_all_browsing_data_then(Box::new(done)) {
            Ok(()) => (CLEAR_LIMIT, "it took too long".to_owned()),
            Err(e) => (Duration::ZERO, e.to_string()),
        };
        let result = Err(error);
        self.send_later(delay, AppEvent::BrowserCleared { clear, result });
        clear
    }

    /// Only the first answer about a clearing counts.
    fn on_browser_cleared(&mut self, clear: u64, result: Result<(), String>) {
        if let Some(wiping) = &mut self.wiping {
            if wiping.clears.contains(&clear) {
                wiping.clears.retain(|waiting| *waiting != clear);
                wiping.error = wiping.error.take().or(result.err());
                self.finish_wipe();
            }
            return;
        }
        let is_waiting = |state: &PaneState| {
            let login = state.login.as_ref();
            login.is_some_and(|login| login.clear == Some(clear))
        };
        let Some(pane) = self.states.iter().position(is_waiting) else {
            return;
        };
        match result {
            Ok(()) => {
                if let Some(login) = &mut self.states[pane].login {
                    login.clear = None;
                }
                let view = self.states[pane].view;
                self.prepare_scripts(pane, move |scripts| AppEvent::LoginReady { view, scripts });
            }
            Err(e) => {
                self.states[pane].login = None;
                // Loaded again, the page also saves Vencord's data again.
                self.open_in_pane(pane, pane::DISCORD_URL);
                show_error(format!(
                    "The account was not switched, as Nebula could not sign out of Discord: {e}\n\n\
                     Close Nebula, open it again and switch once more."
                ));
            }
        }
    }

    /// Opens the login page in a new view. The page that asked for the switch is closed, along
    /// with its scripts and its hold on any window it opened, so none of them see the login.
    fn open_login(&mut self, old_view: u64, scripts: &[String]) {
        let Some(index) = self.pane_of(old_view) else {
            return;
        };
        let Some(mut login) = self.states[index].login.take_if(|login| !login.is_open) else {
            return;
        };
        let bounds = self.pane_bounds(index, self.panes.len());
        let view_number = self.next_view();
        let built = pane::build_discord(
            &self.window,
            &mut self.contexts[index],
            scripts,
            background_color(&self.data_dir),
            pane::Client {
                view: view_number,
                is_split: index > 0,
                url: pane::LOGIN_URL,
            },
            self.proxy.clone(),
            bounds,
        );
        match built {
            Ok(view) => {
                login.is_open = true;
                let mut state = PaneState::new(view_number);
                state.login = Some(login);
                self.replace_pane(index, view, state);
                self.zoom_pane(index);
            }
            Err(e) => {
                // The old page's scripts may still be running, so the login is not filled in.
                show_error(format!(
                    "Nebula could not open the login page of the other account: {e}"
                ));
                self.open_in_pane(index, pane::LOGIN_URL);
            }
        }
    }

    /// Gets the newest of Vencord's data from the pages, then installs the update if it is still
    /// wanted. Until then it counts as being downloaded, so it is not started twice.
    fn prepare_update(&mut self) {
        self.update.is_downloading = true;
        if !self.update.is_wanted {
            return self.discard_update();
        }
        for pane in 0..self.panes.len() {
            self.call_page(pane, "__nebulaVencordFlush", "");
        }
        self.send_later(VENCORD_FLUSH_DELAY, AppEvent::InstallUpdate);
    }

    /// Puts the downloaded update in place, unless that is done already. `UpdateInstalled` or
    /// `UpdateFailed` follows.
    fn install_update(&mut self, control_flow: &mut ControlFlow) {
        if let Some(installed) = self.update.installed.take() {
            self.update.is_downloading = false;
            self.start_update(installed, control_flow);
        } else if self.may_update() {
            self.update.is_downloading = self.update_jobs.send(updater::Job::Install).is_ok();
        } else {
            self.discard_update();
        }
    }

    fn discard_update(&mut self) {
        self.update.is_downloading = false;
        let _ = self.update_jobs.send(updater::Job::Discard);
    }

    /// "Later" may have been the last answer, and setup or a wipe may have started since.
    fn may_update(&self) -> bool {
        self.update.is_wanted && !self.is_in_setup && !self.is_wiped
    }

    /// Restarts into an update that is in place. If it cannot start, the version before it is put
    /// back, and trying again downloads it again.
    fn start_update(&mut self, installed: updater::Installed, control_flow: &mut ControlFlow) {
        if !self.may_update() {
            if updater::rollback(&installed.exe).is_err() {
                self.update.installed = Some(installed);
            }
            return;
        }
        // The new version reads the settings and the copy of Vencord's data as soon as it starts.
        userdata::flush();
        self.vencord_writer.flush();
        self.saver.flush();
        match updater::start_new(&installed) {
            Ok(()) => {
                // Every window has to move to the new version.
                siblings::tell(News::Quit);
                *control_flow = ControlFlow::Exit;
            }
            Err(e) => {
                let error = match updater::rollback(&installed.exe) {
                    Ok(()) => format!("The previous version was put back, as Nebula {e}"),
                    Err(back) => {
                        self.update.installed = Some(installed);
                        format!("The new version is in place, but Nebula {e}, and {back}")
                    }
                };
                self.show_update_error(&error);
            }
        }
    }

    fn show_update_error(&self, error: &str) {
        self.call_page(self.update_pane(), "__nebulaUpdateError", &js_string(error));
    }

    /// Looks up the files in the background. Nothing is cleared until the command is ready.
    fn wipe(&self, form: u64) {
        let data_dir = self.data_dir.clone();
        let proxy = self.proxy.clone();
        thread::spawn(move || {
            let result = wipe::command(&data_dir);
            if result.is_ok() {
                siblings::close_others();
            }
            let _ = proxy.send_event(AppEvent::WipeCommand { form, result });
        });
    }

    fn save_vencord_data(&self, pane: usize, copy: &str) {
        if self.states[pane].is_signing_out() {
            return;
        }
        self.vencord_writer
            .save(profile_dir(&self.data_dir, pane), copy.to_owned());
    }

    /// Locking Nebula meanwhile closed the form, and calls the wipe off.
    fn on_wipe_command(&mut self, number: u64, result: Result<String, String>) {
        let Some(form) = self.form.as_mut().filter(|form| form.number == number) else {
            return;
        };
        let command = match result {
            Ok(command) => command,
            Err(e) => return form.fail(&format!("Nebula could not prepare the wipe: {e}")),
        };
        self.is_wiped = true;
        // The copy of Vencord's data stays until the command is run, which deletes it too.
        self.vencord_writer.close();
        // It saves its notes and timer by itself.
        self.close_dock();
        self.saver.close();
        for pane in 0..self.panes.len() {
            self.call_page(pane, "__nebulaVencordStop", "");
        }
        if let Err(e) = startup::set_enabled(false) {
            eprintln!("{e}");
        }
        let clears = (0..self.panes.len())
            .map(|pane| self.clear_browser(pane))
            .collect();
        self.wiping = Some(Wiping {
            command,
            clears,
            error: None,
        });
    }

    /// Shows the command once every browser profile is cleared, or could not be.
    fn finish_wipe(&mut self) {
        let Some(wiping) = self.wiping.take_if(|wiping| wiping.clears.is_empty()) else {
            return;
        };
        if let Some(form) = &mut self.form {
            form.is_busy = false;
            form.call("__nebulaFormCommand", &js_string(&wiping.command));
        }
        if let Some(e) = wiping.error {
            show_error(format!(
                "Nebula could not clear the data of its browser, so you may still be signed in: \
                 {e}\n\nThe command removes that data too. Close Nebula and run it."
            ));
        }
    }

    fn restart_setup(&mut self) {
        // Setup has no way to leave full screen.
        self.leave_fullscreen();
        // Opened first, so that nothing is lost if it cannot be. It starts from what is saved.
        self.saver.flush();
        let view_number = self.next_view();
        let bounds = self.pane_bounds(0, 1);
        let built = pane::build_setup(
            &self.window,
            &mut self.contexts[0],
            view_number,
            &self.data_dir,
            background_color(&self.data_dir),
            self.proxy.clone(),
            bounds,
        );
        let opened = built.map_err(|e| e.to_string()).and_then(|view| {
            setup::reopen(&self.data_dir).map_err(|e| e.to_string())?;
            Ok(view)
        });
        let view = match opened {
            Ok(view) => view,
            Err(e) => {
                if let Some(form) = &mut self.form {
                    form.fail(&format!("Nebula could not open setup: {e}"));
                }
                return;
            }
        };
        self.close_form();
        self.is_in_setup = true;
        // Setup may move the program the other windows run from.
        siblings::tell(News::Quit);
        // Setup takes the whole window: close the dock and any second client.
        self.dock = None;
        self.weather.set_visible(false, &self.proxy);
        self.close_other_panes();
        self.replace_pane(0, view, PaneState::new(view_number));
        self.is_page_ready = false;
        self.installed_exe = None;
        // An update that is still on its way must not restart Nebula in the middle of setup.
        self.update.is_wanted = false;
    }

    /// What the lock has put in place of Discord.
    fn shown(&self) -> Shown {
        let mode = match (&self.cover, &self.next_cover) {
            (Some(cover), _) if cover.is_passed => return Shown::Opening,
            (Some(cover), _) => cover.mode,
            (None, Some(next)) => next.mode,
            (None, None) => return Shown::Discord,
        };
        match mode {
            lock::Mode::Unlock => Shown::Lock,
            lock::Mode::Change | lock::Mode::Remove => Shown::AsksOldPin,
            lock::Mode::Set => Shown::ChoosesPin,
        }
    }

    fn is_locked(&self) -> bool {
        self.shown() == Shown::Lock
    }

    /// Whether the lock screen is there, for whatever reason, or should be.
    fn is_covered(&self) -> bool {
        self.cover.is_some() || self.next_cover.is_some()
    }

    /// Whether the lock screen or one of Nebula's own questions is in the place of the panes.
    fn hides_panes(&self) -> bool {
        self.is_covered() || self.form.is_some()
    }

    /// Hides Discord, and the windows it popped out, behind the lock screen. Calls keep running.
    fn cover(&mut self, mode: lock::Mode) {
        // By then nothing private is shown, and the command must stay readable.
        if self.is_wiped {
            return;
        }
        let is_lock = mode == lock::Mode::Unlock;
        // Choosing a PIN can wait, and the window would come back blank.
        if (is_lock && self.is_locked()) || (!is_lock && self.window.is_minimized()) {
            return;
        }
        self.show_all_panes();
        for view in &self.panes {
            let _ = view.set_visible(false);
        }
        self.cover = None;
        self.form = None;
        // Discord stays hidden for as long as the lock screen cannot be made.
        self.next_cover = Some(NextCover {
            mode,
            is_waiting: false,
            has_failed: false,
        });
        if is_lock {
            popups::hide(&self.browsers());
        }
        self.send_locked();
        self.make_cover(OPEN_RETRIES);
    }

    /// Makes the lock screen that is waited for. A browser that is busy gets some more tries.
    fn make_cover(&mut self, retries_left: u32) {
        let is_minimized = self.window.is_minimized();
        let Some(next) = &mut self.next_cover else {
            return;
        };
        next.is_waiting = false;
        // It cannot be made then, and is once the window is back.
        if is_minimized {
            return;
        }
        let mode = next.mode;
        let number = self.next_view();
        let mut context = WebContext::new(Some(self.data_dir.clone()));
        let built = pane::build_lock(
            &self.window,
            &mut context,
            number,
            &lock::page_config(&self.data_dir, mode, self.has_background),
            background_color(&self.data_dir),
            self.proxy.clone(),
            self.pane_bounds(0, 1),
        );
        let error = match built {
            Ok(view) => {
                self.next_cover = None;
                self.cover = Some(Cover {
                    view,
                    _context: context,
                    number,
                    mode,
                    is_busy: false,
                    is_passed: false,
                });
                self.sync_weather();
                self.layout();
                if self.window.is_focused() {
                    self.focus_view();
                }
                return;
            }
            Err(e) => e,
        };
        let Some(next) = &mut self.next_cover else {
            return;
        };
        // Without WebView2 there is nothing to wait for.
        if retries_left > 0 && wry::webview_version().is_ok() {
            next.is_waiting = true;
            let retries_left = retries_left - 1;
            self.send_later(OPEN_RETRY_DELAY, AppEvent::RetryCover { retries_left });
            return;
        }
        let has_told = std::mem::replace(&mut next.has_failed, true);
        if mode != lock::Mode::Unlock {
            self.uncover();
        }
        if !has_told {
            show_error(webview_error(&error));
        }
    }

    /// Tries once more when the user comes back to a window that has no lock screen.
    fn retry_failed_cover(&mut self) {
        let next = self.next_cover.as_ref();
        if next.is_some_and(|next| next.has_failed && !next.is_waiting) {
            self.make_cover(0);
        }
    }

    fn uncover(&mut self) {
        self.cover = None;
        self.next_cover = None;
        for view in &self.panes {
            let _ = view.set_visible(true);
        }
        popups::show(&self.browsers());
        self.send_locked();
        self.sync_weather();
        self.layout();
        if self.window.is_focused() {
            self.focus_view();
        }
    }

    fn send_locked(&self) {
        // So that notifications do not show what they are about.
        let is_locked = self.is_locked().to_string();
        for pane in 0..self.panes.len() {
            self.call_page(pane, "__nebulaLocked", &is_locked);
        }
        if let Some(dock) = &self.dock {
            dock.call("__nebulaLocked", &self.is_covered().to_string());
        }
    }

    /// Locks every window, or lets the user choose a PIN first.
    fn lock(&mut self) {
        if !lock::is_set(&self.data_dir) {
            return self.set_up_lock(lock::Mode::Set);
        }
        self.take_lock_step(lock_state::on_lock(true, self.shown()));
        siblings::tell(News::Lock);
    }

    fn set_up_lock(&mut self, mode: lock::Mode) {
        // The page may not know yet what another window changed.
        if lock::is_set(&self.data_dir) != (mode != lock::Mode::Set) {
            return self.sync_settings();
        }
        self.cover(mode);
    }

    /// Tells every page, and the other windows, whether there is a PIN now.
    fn sync_settings(&self) {
        for pane in 0..self.panes.len() {
            self.sync_pane(pane);
        }
        siblings::tell(News::Settings);
    }

    fn on_cover(&mut self, number: u64, body: &str, control_flow: &mut ControlFlow) {
        let Some(cover) = self.cover.as_mut().filter(|cover| cover.number == number) else {
            return;
        };
        match PageMessage::parse(body) {
            Some(PageMessage::Window(command)) => {
                return self.on_window_command(command, control_flow);
            }
            Some(PageMessage::ToggleFullscreen) => return self.toggle_fullscreen(),
            _ => {}
        }
        match body {
            "cover:ready" => {
                let maximized = self.is_maximized.to_string();
                cover.call("__nebulaMaximized", &maximized);
                if self.has_background {
                    self.send_background(BackgroundTarget::Cover);
                }
                self.resend_place();
            }
            "cover:done" if cover.is_passed => self.uncover(),
            "cover:cancel" if cover.mode != lock::Mode::Unlock && !cover.is_busy => self.uncover(),
            _ if cover.is_busy || cover.is_passed => {}
            _ => {
                let data_dir = self.data_dir.clone();
                let proxy = self.proxy.clone();
                // Hashing a PIN is slow on purpose.
                if let Some(pin) = body.strip_prefix("pin:") {
                    cover.is_busy = true;
                    let pin = pin.to_owned();
                    thread::spawn(move || {
                        let result = lock::check(&data_dir, &pin);
                        let cover = number;
                        let _ = proxy.send_event(AppEvent::PinChecked { cover, result });
                    });
                } else if let Some(pin) = body.strip_prefix("pin-new:") {
                    let error = if cover.mode != lock::Mode::Set {
                        "Enter the PIN you use now first."
                    } else if !lock::is_valid_pin(pin) {
                        "That PIN cannot be used. Choose another one."
                    } else {
                        ""
                    };
                    // The page waits for an answer.
                    if !error.is_empty() {
                        return cover.call("__nebulaLockError", &js_string(error));
                    }
                    cover.is_busy = true;
                    let pin = pin.to_owned();
                    thread::spawn(move || {
                        let result = lock::save_pin(&data_dir, &pin)
                            .map_err(|e| format!("The PIN could not be saved: {e}"));
                        let cover = number;
                        let _ = proxy.send_event(AppEvent::PinSaved { cover, result });
                    });
                }
            }
        }
    }

    fn on_pin_checked(&mut self, number: u64, result: lock::Check) {
        let Some(cover) = self.cover.as_mut().filter(|cover| cover.number == number) else {
            return;
        };
        cover.is_busy = false;
        match result {
            lock::Check::Right => {}
            lock::Check::Wrong { wait } => {
                return cover.call("__nebulaWrong", &wait.to_string());
            }
            lock::Check::Unreadable => {
                let error = "Nebula could not read your saved PIN just now. Try again in a moment.";
                return cover.call("__nebulaLockError", &js_string(error));
            }
            // Another window removed it, so there is nothing to ask for.
            lock::Check::NoPin => {
                self.uncover();
                self.sync_unlocked();
                return self.sync_settings();
            }
        }
        match cover.mode {
            lock::Mode::Unlock => {
                cover.is_passed = true;
                cover.call("__nebulaPassed", "");
                self.sync_unlocked();
                siblings::tell(News::Unlock);
            }
            // From here on it is the same as choosing the first PIN.
            lock::Mode::Change => {
                cover.mode = lock::Mode::Set;
                cover.call("__nebulaChoose", "");
            }
            lock::Mode::Remove => match lock::remove_pin(&self.data_dir) {
                Ok(()) => {
                    cover.is_passed = true;
                    cover.call("__nebulaPassed", "");
                    self.sync_settings();
                }
                Err(e) => {
                    let error = js_string(&format!("The PIN could not be removed: {e}"));
                    cover.call("__nebulaLockError", &error);
                }
            },
            // The page was loaded again and forgot how far it was.
            lock::Mode::Set => cover.call("__nebulaChoose", ""),
        }
    }

    fn on_pin_saved(&mut self, number: u64, result: Result<(), String>) {
        if let Some(cover) = self.cover.as_mut().filter(|cover| cover.number == number) {
            cover.is_busy = false;
            match &result {
                Ok(()) => {
                    cover.is_passed = true;
                    cover.call("__nebulaPassed", "");
                }
                Err(e) => cover.call("__nebulaLockError", &js_string(e)),
            }
        }
        if result.is_ok() {
            self.sync_settings();
        }
    }

    /// The search waits for the network, so it happens off the UI thread.
    fn search_places(&mut self, pane: usize, request: &str) {
        if !self.place_searches.allows(Instant::now()) {
            return;
        }
        let request = request.to_owned();
        let view = self.states[pane].view;
        let proxy = self.proxy.clone();
        thread::spawn(move || {
            if let Some(answer) = places::answer(&request) {
                let _ = proxy.send_event(AppEvent::PlacesFound { view, answer });
            }
        });
    }

    /// Installing goes through files and shortcuts, so it happens off the UI thread.
    fn finish_setup(&mut self, json: &str) {
        if self.is_installing {
            return;
        }
        self.is_installing = true;
        // A saved custom theme can be kept when setup is run again.
        let has_custom = themes::saved_custom(&self.data_dir).is_some();
        let choices = setup::parse_choices(json, |id| {
            themes::known_theme(id).or_else(|| (has_custom && id == "custom").then_some("custom"))
        });
        let data_dir = self.data_dir.clone();
        let proxy = self.proxy.clone();
        thread::spawn(move || {
            let result = choices.and_then(|choices| setup::finish(&choices, &data_dir));
            let _ = proxy.send_event(AppEvent::SetupFinished(result));
        });
    }

    fn on_setup_finished(
        &mut self,
        result: Result<PathBuf, String>,
        control_flow: &mut ControlFlow,
    ) {
        self.is_installing = false;
        // After an error the window stays, so it can be read.
        if std::mem::take(&mut self.closes_after_install) && result.is_ok() {
            *control_flow = ControlFlow::Exit;
            return;
        }
        let script = match result {
            Ok(exe) => {
                let folder = exe
                    .parent()
                    .map(|dir| dir.display().to_string())
                    .unwrap_or_default();
                self.installed_exe = Some(exe);
                format!("window.__nebulaSetupDone({});", js_string(&folder))
            }
            Err(message) => format!("window.__nebulaSetupError({});", js_string(&message)),
        };
        run_script(self.panes.first(), &script);
    }

    fn close_setup(&self, control_flow: &mut ControlFlow) {
        let Some(exe) = &self.installed_exe else {
            return;
        };
        match setup::open_installed(exe) {
            Ok(()) => *control_flow = ControlFlow::Exit,
            Err(e) => {
                show_error(format!("Nebula is installed, but could not be opened: {e}"));
            }
        }
    }
}

/// Nebula's own questions, which Discord's page can only ask for. See `form.rs`.
impl App {
    /// Opens a question for the page in pane number `pane`, unless there is one already.
    fn ask(&mut self, pane: usize, task: Task) {
        if self.questions.allows(Instant::now()) {
            self.open_form(pane, task);
        }
    }

    fn open_form(&mut self, pane: usize, task: Task) {
        let is_shown = self.window.is_visible() && !self.window.is_minimized();
        if self.hides_panes() || self.is_in_setup || self.is_wiped || !is_shown {
            return;
        }
        self.show_all_panes();
        let number = self.next_view();
        let mut context = WebContext::new(Some(self.data_dir.clone()));
        let built = pane::build_form(
            &self.window,
            &mut context,
            number,
            &form::page_config(&self.data_dir, &task),
            background_color(&self.data_dir),
            self.proxy.clone(),
            self.pane_bounds(0, 1),
        );
        match built {
            Ok(view) => {
                self.form = Some(Form {
                    view,
                    _context: context,
                    number,
                    pane,
                    task,
                    is_busy: false,
                });
                for view in &self.panes {
                    let _ = view.set_visible(false);
                }
                self.layout();
                if self.window.is_focused() {
                    self.focus_view();
                }
            }
            Err(e) => updater::show_error(&webview_error(&e)),
        }
    }

    /// Shows Discord again, unless the lock screen is there.
    fn close_form(&mut self) {
        if self.form.take().is_none() || self.is_covered() {
            return;
        }
        for view in &self.panes {
            let _ = view.set_visible(true);
        }
        self.layout();
        if self.window.is_focused() {
            self.focus_view();
        }
    }

    fn on_form(&mut self, number: u64, body: &str, control_flow: &mut ControlFlow) {
        let is_maximized = self.is_maximized.to_string();
        let Some(form) = self.form.as_mut().filter(|form| form.number == number) else {
            return;
        };
        match PageMessage::parse(body) {
            Some(PageMessage::Window(command)) => {
                return self.on_window_command(command, control_flow);
            }
            Some(PageMessage::ToggleFullscreen) => return self.toggle_fullscreen(),
            _ => {}
        }
        let Some(answer) = Answer::parse(body) else {
            return;
        };
        match answer {
            Answer::Ready => {
                form.call("__nebulaMaximized", &is_maximized);
                self.send_edges();
            }
            Answer::Quit => {
                if self.is_wiped {
                    *control_flow = ControlFlow::Exit;
                }
            }
            _ if self.is_wiped => {}
            Answer::Cancel => {
                // Trying a password changes nothing yet, so that can be called off.
                if !form.is_busy || matches!(form.task, Task::Import(_)) {
                    self.close_form();
                }
            }
            _ if form.is_busy => {}
            answer => {
                form.is_busy = true;
                self.on_answer(answer);
            }
        }
    }

    /// Does what the open form asked about.
    fn on_answer(&mut self, answer: Answer) {
        let Some(form) = &mut self.form else {
            return;
        };
        let (number, pane) = (form.number, form.pane);
        let accounts_file = self.accounts_file.clone();
        let proxy = self.proxy.clone();
        match (&form.task, answer) {
            (
                Task::AddAccount,
                Answer::Account {
                    name,
                    email,
                    password,
                },
            ) => {
                thread::spawn(move || {
                    let result = accounts::update(&accounts_file, |list| {
                        accounts::add(list, &name, &email, &password)?;
                        Ok(())
                    });
                    let form = number;
                    let _ = proxy.send_event(AppEvent::AccountsChanged { form, result });
                });
            }
            (Task::RemoveAccount(account), Answer::Yes) => {
                let id = account.id.clone();
                thread::spawn(move || {
                    let result = accounts::update(&accounts_file, |list| {
                        accounts::remove(list, &id);
                        Ok(())
                    });
                    let form = number;
                    let _ = proxy.send_event(AppEvent::AccountsChanged { form, result });
                });
            }
            (Task::SwitchAccount(account), Answer::Yes) => {
                let id = account.id.clone();
                thread::spawn(move || {
                    let result = accounts::find(&accounts_file, &id);
                    let form = number;
                    let _ = proxy.send_event(AppEvent::AccountFound { form, result });
                });
            }
            (Task::Export, Answer::Password(password)) if form::is_export_password(&password) => {
                self.close_form();
                self.export(pane, Some(password));
            }
            (Task::Export, Answer::WithoutAccounts) => {
                self.close_form();
                self.export(pane, None);
            }
            (Task::Import(backup), Answer::Password(password)) => {
                let backup = backup.clone();
                thread::spawn(move || {
                    let result = backup.unlock(&password);
                    let form = number;
                    let _ = proxy.send_event(AppEvent::BackupUnlocked { form, result });
                });
            }
            (Task::Import(backup), Answer::WithoutAccounts) => {
                let backup = backup.clone();
                self.close_form();
                self.restore(pane, backup, Vec::new(), 0);
            }
            (Task::RestartSetup, Answer::Yes) => self.restart_setup(),
            (Task::Wipe, Answer::Yes) => self.wipe(number),
            // An answer to something else.
            _ => form.is_busy = false,
        }
    }

    fn on_accounts_changed(&mut self, number: u64, result: Result<Vec<accounts::Entry>, String>) {
        let form = self.form.as_mut().filter(|form| form.number == number);
        match (result, form) {
            (Ok(list), form) => {
                let pane = form.map(|form| form.pane);
                self.saved_accounts = list;
                // Locking Nebula meanwhile has closed the form already.
                if let Some(pane) = pane {
                    self.close_form();
                    self.send_accounts(pane, None);
                }
            }
            (Err(e), Some(form)) => form.fail(&e),
            (Err(e), None) => eprintln!("{e}"),
        }
    }

    fn on_account_found(&mut self, number: u64, result: Result<accounts::Account, String>) {
        let Some(form) = self.form.as_mut().filter(|form| form.number == number) else {
            return;
        };
        if !matches!(form.task, Task::SwitchAccount(_)) {
            return;
        }
        match result {
            Ok(account) => {
                let pane = form.pane;
                self.close_form();
                self.switch_account(pane, account);
            }
            Err(e) => form.fail(&e),
        }
    }

    /// The settings are as they were before, so the pages get them again.
    fn on_save_failed(&self, error: &str) {
        /// Held while a message is open, so a full disk does not open one after another.
        static SHOWN: Mutex<()> = Mutex::new(());
        if !self.is_in_setup {
            for pane in 0..self.panes.len() {
                self.sync_pane(pane);
            }
        }
        let text = format!("Nebula could not save your last change: {error}");
        thread::spawn(move || {
            if let Ok(_shown) = SHOWN.try_lock() {
                updater::show_error(&text);
            }
        });
    }
}
