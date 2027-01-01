//! The window, its panes and dock, and everything that happens to them.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::mpsc::Sender,
    thread,
    time::{Duration, Instant},
};

use serde_json::{json, Value};
use tao::{
    event::{Event, StartCause, WindowEvent},
    event_loop::{ControlFlow, EventLoop, EventLoopProxy},
    window::{Fullscreen, Icon, ResizeDirection, Window, WindowBuilder},
};
use wry::{Rect, WebContext, WebView, RGBA};

use crate::{
    accounts, background,
    backup::{self, Backup},
    badge, dialogs,
    dock::{self, Dock},
    flavor, fonts, foreground, instance,
    links::{self, Sender as PageSender},
    lock,
    lookup::{self, Avatar},
    memory,
    message::{PageMessage, WindowCommand},
    pane,
    places::{self, Place},
    prefs, setup,
    siblings::{self, News},
    startup, themes,
    tray::{self, Tray},
    updater::{self, Offer},
    userdata, vencord, vencord_data,
    weather::Weather,
    window_state::{self, WindowState},
    wipe, APP_NAME,
};

/// Browser profile folder of the right-hand pane, so it has its own login.
const RIGHT_PANE_PROFILE: &str = "right-pane";
/// Gives Discord time to forget the old session before the login page loads.
const SIGN_OUT_DELAY: Duration = Duration::from_millis(1500);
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
/// Starting Discord leaves a lot of memory behind, so that is given back soon after. More than
/// once, as on a slow PC or connection Discord is still starting the first time.
const STARTUP_TRIMS: [Duration; 3] = [
    Duration::from_secs(8),
    Duration::from_secs(10),
    Duration::from_secs(20),
];
const TRIM_EVERY: Duration = Duration::from_secs(5 * 60);
/// Opening many chats fills it up sooner than that, so it is also measured now and then.
const TRIM_ABOVE_BYTES: u64 = 420 * 1024 * 1024;
const TRIM_LOOK_EVERY: Duration = Duration::from_secs(5);
/// What Discord really needs can be more than that, and must not be let go of over and over.
const TRIM_REST: Duration = Duration::from_secs(45);
/// Going through many chats at once gets here within seconds, nearly all of it left over. That is
/// let go of without waiting for a pause, for as long as the mouse or keyboard is in use. Discord
/// has to load some of it again each time, so more often than this makes scrolling cost more.
const TRIM_BUSY_ABOVE_BYTES: u64 = 420 * 1024 * 1024;
const TRIM_BUSY_REST: Duration = Duration::from_secs(3);
const TRIM_BUSY_LOOK_EVERY: Duration = Duration::from_millis(250);
const TRIM_BUSY_IDLE: Duration = Duration::from_secs(5);
/// When it fills up again at once this many times in a row, Discord really needs that much. Then
/// it is only let go of now and then, until it has once stayed low for a while.
const TRIM_BUSY_MOST: usize = 40;
const TRIM_BUSY_LONG_REST: Duration = Duration::from_secs(10);
const TRIM_BUSY_CALM: Duration = Duration::from_secs(5);
/// Later ones wait for a pause this long in what the user is doing, so they do not get in the way.
const TRIM_PAUSE: Duration = Duration::from_secs(3);
/// Someone who hardly stops only gets a short pause.
const TRIM_PATIENCE: Duration = Duration::from_secs(60);
const TRIM_SHORT_PAUSE: Duration = Duration::from_secs(1);
/// How long the browser gets to let go of memory before it may use it freely again.
const TRIM_TIME: Duration = Duration::from_secs(12);
/// A call or stream fills it up by itself, so there it also happens while nobody touches anything.
/// Sound and video keep running, but it is done less often than for someone opening chats.
const TRIM_CALL_REST: Duration = Duration::from_secs(5);
const TRIM_CALL_LOOK_EVERY: Duration = Duration::from_secs(1);
/// The window reports every step of a drag, so its place is saved once it rests.
const SAVE_WINDOW_DELAY: Duration = Duration::from_secs(1);

#[derive(Debug)]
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
    /// The browser had its time to let go of memory.
    Trimmed(usize),
    /// A user ID typed into the dock.
    Lookup(String),
    SaveAvatar(Avatar),
    /// `false` means the user closed the dialog.
    AvatarSaved(Result<bool, String>),
    /// The JSON answer to a place search.
    PlacesFound {
        pane: usize,
        answer: String,
    },
    /// `false` means the user closed the dialog.
    Exported {
        pane: usize,
        result: Result<bool, String>,
    },
    BackupRead {
        pane: usize,
        result: Result<Option<Backup>, String>,
    },
    BackupUnlocked {
        pane: usize,
        backup: Backup,
        result: Result<Vec<accounts::Account>, String>,
    },
    LoadLogin {
        view: u64,
    },
    RetrySplit {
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
    UpdateFailed(String),
    WipeCommand {
        pane: usize,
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
    /// Resetting the lock waits for the pages, then for the browser.
    ResetLock(ResetStep),
}

#[derive(Clone, Copy, Debug)]
pub enum ResetStep {
    Clear,
    Restart,
}

/// Which views a background picture is for.
#[derive(Clone, Copy, Debug)]
pub enum BackgroundTarget {
    Pane(usize),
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
    is_resetting: bool,
}

impl Cover {
    fn call(&self, function: &str, argument: &str) {
        run_script(
            Some(&self.view),
            &format!("window.{function} && window.{function}({argument});"),
        );
    }
}

/// A login that is filled in once the login page Nebula opens for it has loaded.
struct PendingLogin {
    account: accounts::Account,
    vencord: Option<String>,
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
    installed: Option<PathBuf>,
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
    /// When memory was last given back, and how often.
    last_trim: Instant,
    trims: usize,
    /// How many times in a row memory was let go of and soon filled up again.
    quick_trims: usize,
    /// Since when it should be given back again, while that waits for a pause.
    due_since: Option<Instant>,
    has_background: bool,
    /// Counts picture changes, so one that loaded too late can be dropped.
    background_changes: u32,
    /// A backup waiting for its password, and the pane that chose it.
    pending_backup: Option<(usize, Backup)>,
    is_maximized: bool,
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
    /// Locked without a lock screen yet, which cannot be made while the window is minimized.
    awaits_cover: bool,

    is_in_setup: bool,
    installed_exe: Option<PathBuf>,

    saved_accounts: Vec<accounts::Account>,
    accounts_file: PathBuf,
    vencord_writer: vencord_data::Writer,

    update_jobs: Sender<updater::Job>,
    update: Update,
    is_page_ready: bool,
    /// Set once the browser data was wiped, so nothing is saved again.
    is_wiped: bool,
}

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

fn report(what: &str, result: std::io::Result<()>) {
    if let Err(e) = result {
        eprintln!("could not save {what}: {e}");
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

        if prefs::vencord(&data_dir) && !is_extra {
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
                    first_script: None,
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

        updater::remove_leftover();
        let update_jobs = updater::start(data_dir.clone(), proxy.clone(), !is_extra);
        // Setup may be about to put Nebula somewhere else.
        if !is_in_setup {
            startup::refresh_path();
        }

        let accounts_file = data_dir.join(accounts::FILE_NAME);
        // Read again whenever the list is shown or changed.
        let saved_accounts = accounts::load(&accounts_file).unwrap_or_default();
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
            last_trim: Instant::now(),
            trims: 0,
            quick_trims: 0,
            due_since: None,
            has_background: background::is_wanted(&data_dir),
            background_changes: 0,
            pending_backup: None,
            is_maximized: false,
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
            awaits_cover: false,
            is_in_setup,
            installed_exe: None,
            saved_accounts,
            accounts_file,
            vencord_writer: vencord_data::Writer::start(),
            update_jobs,
            update: Update::default(),
            is_page_ready: false,
            is_wiped: false,
            data_dir,
        };
        if !is_in_setup {
            app.zoom_pane(0);
            // A window opened beside an unlocked one belongs to the same session.
            let is_open = is_extra && lock::is_any_unlocked();
            if lock::is_set(&app.data_dir) && !is_open {
                app.cover(lock::Mode::Unlock)?;
            } else {
                lock::set_unlocked(true);
            }
        }
        if dock_on {
            app.open_dock();
        }
        tray::watch(app.window_handle(), app.proxy.clone());
        siblings::watch(app.window_handle(), app.proxy.clone());
        app.sync_tray();
        foreground::watch(app.proxy.clone());
        app.check_trim_in(STARTUP_TRIMS[0]);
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
                    WindowEvent::Focused(true) => self.focus_view(),
                    _ => {}
                },
                Event::UserEvent(event) => self.on_event(event, control_flow),
                Event::LoopDestroyed => {
                    self.save_window();
                    self.vencord_writer.flush();
                    // Removes the icon, which would stay until the mouse passes over it.
                    self.tray = None;
                    return;
                }
                _ => {}
            }
            if self.save_window_at.is_some_and(|at| at <= Instant::now()) {
                self.save_window();
            }
            if let (ControlFlow::Wait, Some(at)) = (*control_flow, self.save_window_at) {
                *control_flow = ControlFlow::WaitUntil(at);
            }
        })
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
                userdata::set(&self.data_dir, window_state::KEY, &state.to_text()),
            );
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
            *control_flow = ControlFlow::Exit;
            return;
        }
        self.leave_fullscreen();
        self.settle_minimized();
        self.window.set_visible(false);
        self.on_foreground_changed();
        // For the user this closed Nebula, so it asks when it comes back.
        if lock::is_set(&self.data_dir) {
            lock::set_unlocked(false);
            self.follow_lock();
        }
    }

    /// Locks or unlocks this window, which was hidden, to match the ones that are still open.
    fn follow_lock(&mut self) {
        if self.is_in_setup || self.is_wiped || !lock::is_set(&self.data_dir) {
            return;
        }
        if !lock::is_any_unlocked() {
            if let Err(e) = self.cover(lock::Mode::Unlock) {
                eprintln!("{e}");
            }
        } else if self.is_locked() {
            self.uncover();
        }
    }

    fn show_window(&mut self) {
        if !self.window.is_visible() {
            self.follow_lock();
            lock::set_unlocked(!self.is_locked());
        }
        self.window.set_visible(true);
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
        #[cfg(target_os = "windows")]
        {
            use tao::platform::windows::WindowExtWindows;
            let icon = (unread > 0)
                .then(|| Icon::from_rgba(badge::draw(unread), badge::SIZE, badge::SIZE).ok())
                .flatten();
            self.window.set_overlay_icon(icon.as_ref());
        }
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
                let _ = view.set_visible(is_shown && !self.is_covered());
            }
            if let Some(dock) = &self.dock {
                let _ = dock.view.set_visible(pane.is_none());
            }
            if let Some(pane) = pane {
                self.focused = Focused::Pane(pane);
            }
            self.focus_view();
        }
        self.layout();
    }

    fn cover_screen(&self, is_on: bool) {
        #[cfg(target_os = "windows")]
        use tao::platform::windows::WindowExtWindows;

        let is_maximized = self.window_state.is_some_and(|state| state.is_maximized);
        if is_on {
            // A maximized window would stop at the taskbar.
            if is_maximized {
                self.window.set_maximized(false);
            }
            // The shadow takes a pixel from every edge.
            #[cfg(target_os = "windows")]
            self.window.set_undecorated_shadow(false);
            self.window
                .set_fullscreen(Some(Fullscreen::Borderless(None)));
        } else {
            self.window.set_fullscreen(None);
            #[cfg(target_os = "windows")]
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

    fn send_edges(&self) {
        for pane in 0..self.panes.len() {
            self.call_page(pane, "__nebulaEdges", &self.edges(pane).to_string());
        }
        if let Some(cover) = &self.cover {
            let (left, right) = pane::window_edges(0, 1, self.dock_side());
            let edges = json!({ "left": left, "right": right, "fullscreen": self.covers_screen() });
            cover.call("__nebulaEdges", &edges.to_string());
        }
        self.send_dock_maximized();
    }

    /// The dock hides its edges while the window cannot be resized.
    fn send_dock_maximized(&self) {
        if let Some(dock) = &self.dock {
            let is_fixed = self.is_maximized || self.covers_screen();
            dock.call("__nebulaMaximized", &is_fixed.to_string());
        }
    }

    /// Tells every view which part of the window it covers, so one picture runs across them all.
    fn send_spans(&self) {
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
        for (pane, bounds) in bounds.iter().enumerate() {
            self.call_page(pane, "__nebulaSpan", &span(bounds, pane_scale));
        }
        if let Some(dock) = &self.dock {
            let bounds = pane::dock_rect(&self.window, dock.side);
            dock.call("__nebulaSpan", &span(&bounds, dock_scale));
        }
        if let Some(cover) = &self.cover {
            cover.call("__nebulaSpan", &span(&self.pane_bounds(0, 1), dock_scale));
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
            BackgroundTarget::Pane(pane) => pane..pane + 1,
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

    fn on_background_changed(&mut self) {
        self.has_background = background::is_wanted(&self.data_dir);
        self.background_changes = self.background_changes.wrapping_add(1);
        self.send_dock_blur();
        self.send_background(BackgroundTarget::All);
        self.send_spans();
    }

    fn on_resized(&mut self) {
        // Minimizing also reports the window as no longer maximized, which it still is.
        if self.window.is_minimized() {
            return;
        }
        let is_maximized = self.window.is_maximized();
        let has_changed = is_maximized != self.is_maximized;
        self.is_maximized = is_maximized;
        if self.awaits_cover {
            if let Err(e) = self.cover(lock::Mode::Unlock) {
                eprintln!("{e}");
            }
        }
        self.layout();
        self.remember_window();
        if !has_changed {
            return;
        }
        let script =
            format!("window.__nebulaMaximized && window.__nebulaMaximized({is_maximized});");
        let cover = self.cover.as_ref().map(|cover| &cover.view);
        for view in self.panes.iter().chain(cover) {
            run_script(Some(view), &script);
        }
    }

    /// Child web views do not take keyboard focus back by themselves after Alt+Tab.
    fn focus_view(&self) {
        if let Some(cover) = &self.cover {
            let _ = cover.view.focus();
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

    fn page_scripts(&self, pane: usize) -> Vec<String> {
        // The scripts hold the saved copy of Vencord's data, which may still be on its way.
        self.vencord_writer.flush();
        pane::page_scripts(
            &self.data_dir,
            &profile_dir(&self.data_dir, pane),
            self.dock.is_some(),
        )
    }

    /// Puts a new view in place of the one in pane number `pane`.
    fn replace_pane(&mut self, pane: usize, view: WebView, state: PaneState) {
        self.show_all_panes();
        if self.is_covered() {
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
        self.pending_backup.take_if(|(owner, _)| *owner > 0);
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
            Some(message) if self.is_covered() && !message.works_while_locked() => {}
            Some(message) if message.is_allowed_from(sender) => {
                self.on_message(pane, message, control_flow);
            }
            None if sender == PageSender::Discord && !self.is_in_setup && !self.is_covered() => {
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
                *control_flow = ControlFlow::Exit;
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
            AppEvent::TrimCheck => self.on_trim_check(),
            AppEvent::Trimmed(trims) => {
                // In the background it stays low, as it would be soon anyway. Video is the exception.
                let is_streaming = self.states.iter().any(|state| state.is_streaming);
                if (self.is_foreground || is_streaming) && trims == self.trims {
                    self.set_low_memory(false);
                }
            }
            AppEvent::Lookup(id) => self.call_page(0, "__nebulaLookup", &js_string(&id)),
            AppEvent::SaveAvatar(avatar) => self.save_avatar(avatar),
            AppEvent::AvatarSaved(result) => {
                let status = match result {
                    Ok(true) => json!({ "done": "Saved" }),
                    Ok(false) => json!({}),
                    Err(e) => json!({ "error": e }),
                };
                if let Some(dock) = &self.dock {
                    dock.call("__nebulaAvatarSaved", &status.to_string());
                }
            }
            AppEvent::PlacesFound { pane, answer } => {
                self.call_page(pane, "__nebulaPlaces", &answer)
            }
            AppEvent::Exported { pane, result } => {
                let status = match result {
                    Ok(true) => json!({ "done": "Exported." }),
                    Ok(false) => json!({}),
                    Err(e) => json!({ "error": e }),
                };
                self.call_page(pane, "__nebulaData", &status.to_string());
            }
            // Setup was opened meanwhile, and starts from the settings as they are.
            AppEvent::BackupRead { .. } | AppEvent::BackupUnlocked { .. } if self.is_in_setup => {}
            AppEvent::BackupRead { pane, result } => self.on_backup_read(pane, result),
            AppEvent::BackupUnlocked {
                pane,
                backup,
                result,
            } => match result {
                Ok(accounts) => self.restore(pane, &backup, &accounts),
                Err(e) => {
                    // Kept, so the password can be tried again.
                    self.pending_backup = Some((pane, backup));
                    let status = json!({ "locked": true, "error": e });
                    self.call_page(pane, "__nebulaData", &status.to_string());
                }
            },
            AppEvent::LoadLogin { view } => self.open_login(view),
            AppEvent::RetrySplit { retries_left } => self.split(retries_left),
            AppEvent::UpdateChecked { view, result } => self.on_update_checked(view, result),
            AppEvent::UpdateProgress(percent) => {
                let pane = self.update_pane();
                self.call_page(pane, "__nebulaUpdateProgress", &percent.to_string());
            }
            AppEvent::UpdateDownloaded => {
                self.update.is_downloading = false;
                if self.update.is_wanted {
                    self.install_update(control_flow);
                }
            }
            AppEvent::UpdateFailed(error) => {
                self.update.is_downloading = false;
                if self.update.is_wanted {
                    self.show_update_error(&error);
                }
            }
            AppEvent::WipeCommand { pane, result } => self.show_wipe_command(pane, result),
            AppEvent::SetupFinished(result) => self.on_setup_finished(result),
            AppEvent::Cover { cover, body } => self.on_cover(cover, &body, control_flow),
            AppEvent::PinChecked { cover, result } => self.on_pin_checked(cover, result),
            AppEvent::PinSaved { cover, result } => self.on_pin_saved(cover, result),
            AppEvent::ResetLock(step) => self.reset_lock(step, control_flow),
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
            PageMessage::Split => self.split(OPEN_RETRIES),
            PageMessage::Unsplit => self.unsplit(pane),
            PageMessage::NewWindow => self.open_window(),
            PageMessage::UpdateAnswer(wants_update) => {
                self.answer_update(pane, wants_update, control_flow);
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
                    prefs::set_switch(data_dir, "glass", is_on),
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
                    prefs::set_switch(data_dir, "wall-sides", is_on),
                );
                self.sync_other_panes(pane);
            }
            PageMessage::Throttle(is_on) => {
                report(
                    "the power setting",
                    prefs::set_switch(data_dir, "throttle", is_on),
                );
                self.sync_other_panes(pane);
                self.send_dock_idle();
            }
            PageMessage::Performance(is_on) => self.set_performance(is_on),
            PageMessage::Zoom(percent) => {
                report(
                    "the zoom",
                    userdata::set(data_dir, prefs::ZOOM_KEY, &percent.to_string()),
                );
                self.zoom = f64::from(percent) / 100.0;
                for pane in 0..self.panes.len() {
                    self.zoom_pane(pane);
                }
                self.send_spans();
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
                    userdata::set(data_dir, prefs::CLOCK_HOURS_KEY, hours),
                );
                self.send_dock_units();
                self.sync_other_panes(pane);
            }
            PageMessage::TempUnit(unit) => {
                report(
                    "the temperature setting",
                    userdata::set(data_dir, prefs::TEMP_UNIT_KEY, unit),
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
                    updater::show_error(&format!(
                        "Nebula could not change whether it starts with Windows: {e}"
                    ));
                }
            }
            PageMessage::UpdateCheck => self.check_for_update(pane),
            PageMessage::Cursor(id) => {
                if let Some(id) = prefs::known_cursor(id) {
                    report("the cursor", userdata::set(data_dir, "cursor", id));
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
                self.call_page(
                    pane,
                    "__nebulaFonts",
                    &json!(fonts::installed()).to_string(),
                );
            }
            PageMessage::Font(id) => {
                report("the font", userdata::set(data_dir, prefs::FONT_KEY, id));
                if let Some(dock) = &self.dock {
                    dock.call("__nebulaSetFont", &js_string(id));
                }
                self.sync_other_panes(pane);
            }
            PageMessage::HomeLogo(is_on) => {
                report(
                    "the home logo",
                    prefs::set_switch(data_dir, "home-logo", is_on),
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
                    report("the home colour", userdata::set(data_dir, "home-color", id));
                    self.sync_other_panes(pane);
                }
            }
            PageMessage::Dock(is_on) => self.set_dock(pane, is_on),
            PageMessage::DockSide(side) => {
                report(
                    "the dock's side",
                    userdata::set(data_dir, dock::SIDE_KEY, side.id()),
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
                    self.send_background(BackgroundTarget::Pane(pane));
                    self.send_spans();
                }
            }
            PageMessage::BackgroundSet(image) => match background::save(data_dir, image) {
                Ok(()) => {
                    self.on_background_changed();
                    siblings::tell(News::Background);
                }
                Err(e) => self.call_page(pane, "__nebulaBackgroundError", &js_string(&e)),
            },
            PageMessage::BackgroundClear => {
                report("the background", background::remove(data_dir));
                self.on_background_changed();
                siblings::tell(News::Background);
            }
            PageMessage::BackgroundBlur(text) => {
                if let Some(blur) = background::parse_blur(text) {
                    let blur = blur.to_string();
                    report(
                        "the background blur",
                        userdata::set(data_dir, background::BLUR_KEY, &blur),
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
            PageMessage::Export(password) => self.export(pane, password.to_owned()),
            PageMessage::Import => self.choose_backup(pane),
            PageMessage::ImportUnlock(password) => self.unlock_backup(pane, password.to_owned()),
            PageMessage::ImportCancel => {
                self.pending_backup.take_if(|(owner, _)| *owner == pane);
            }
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
            PageMessage::Lock => self.lock(),
            PageMessage::LockSetup(mode) => self.set_up_lock(mode),
            PageMessage::WipeAll => self.wipe(pane),
            PageMessage::WipeClose => *control_flow = ControlFlow::Exit,
            PageMessage::SetupRestart => self.restart_setup(),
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
        let is_maximized = self.is_maximized;
        run_script(
            self.panes.get(pane),
            &format!(
                "window.__nebulaApply && window.__nebulaApply({settings});\n\
                 window.__nebulaMaximized && window.__nebulaMaximized({is_maximized});"
            ),
        );
        self.call_page(pane, "__nebulaEdges", &self.edges(pane).to_string());
        self.send_foreground(pane);
    }

    /// Calls one of the page's `window.__nebula*` functions with a JSON argument.
    pub fn call_page(&self, pane: usize, function: &str, argument: &str) {
        run_script(
            self.panes.get(pane),
            &format!("window.{function} && window.{function}({argument});"),
        );
    }

    fn send_foreground(&self, pane: usize) {
        self.call_page(pane, "__nebulaForeground", &self.is_foreground.to_string());
    }

    fn on_foreground_changed(&mut self) {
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
        let proxy = self.proxy.clone();
        let is_hidden = self.window.is_minimized() || !self.window.is_visible();
        let delay = if is_hidden && !self.is_in_call() {
            HIDDEN_LOW_MEMORY_DELAY
        } else {
            LOW_MEMORY_DELAY
        };
        thread::spawn(move || {
            thread::sleep(delay);
            let _ = proxy.send_event(AppEvent::StillInBackground { switch });
        });
    }

    fn is_in_call(&self) -> bool {
        self.states.iter().any(|state| state.is_in_call)
    }

    /// Whether a call or a stream is running.
    fn is_live(&self) -> bool {
        self.is_in_call() || self.states.iter().any(|state| state.is_streaming)
    }

    /// Whether someone is using Nebula right now. Windows only tells when the mouse or keyboard was
    /// last used in any program, so a game or a browser in front must not count.
    fn is_in_use(&self) -> bool {
        self.is_foreground && foreground::idle_time() < TRIM_BUSY_IDLE
    }

    fn check_trim_in(&self, delay: Duration) {
        let proxy = self.proxy.clone();
        thread::spawn(move || {
            thread::sleep(delay);
            let _ = proxy.send_event(AppEvent::TrimCheck);
        });
    }

    /// How long a pause to wait for before giving memory back, or nothing if it is not time yet.
    fn due_trim_pause(&mut self) -> Option<Duration> {
        let rested = self.last_trim.elapsed();
        let startup = STARTUP_TRIMS.get(self.trims);
        if startup.is_some_and(|wait| rested >= *wait) {
            return Some(Duration::ZERO);
        }
        // Nothing is left over yet while Discord is still loading for the first time.
        let is_busy = self.is_in_use();
        let busy_rest = if self.quick_trims >= TRIM_BUSY_MOST {
            TRIM_BUSY_LONG_REST
        } else if is_busy {
            TRIM_BUSY_REST
        } else {
            TRIM_CALL_REST
        };
        let used = if rested < busy_rest || self.trims == 0 {
            0
        } else {
            self.memory_in_use()
        };
        if used > TRIM_BUSY_ABOVE_BYTES && (is_busy || self.is_live()) {
            return Some(Duration::ZERO);
        }
        if startup.is_some() {
            return None;
        }
        if rested < TRIM_EVERY && (rested < TRIM_REST || used <= TRIM_ABOVE_BYTES) {
            self.due_since = None;
            return None;
        }
        let since = *self.due_since.get_or_insert_with(Instant::now);
        Some(if since.elapsed() < TRIM_PATIENCE {
            TRIM_PAUSE
        } else {
            TRIM_SHORT_PAUSE
        })
    }

    /// What Task Manager shows for Nebula and its browser together.
    fn memory_in_use(&self) -> u64 {
        let browser = self.panes.first().and_then(pane::browser_process);
        browser.map_or(0, memory::in_use)
    }

    /// Gives memory back every now and then, in front and during calls too.
    fn on_trim_check(&mut self) {
        let look_every = if self.is_in_use() {
            TRIM_BUSY_LOOK_EVERY
        } else if self.is_live() {
            TRIM_CALL_LOOK_EVERY
        } else {
            TRIM_LOOK_EVERY
        };
        let Some(pause) = self.due_trim_pause() else {
            return self.check_trim_in(look_every);
        };
        // Nobody notices it in the background.
        let idle = foreground::idle_time();
        if self.is_foreground && idle < pause {
            return self.check_trim_in(pause - idle);
        }
        // Memory is only let go of on the way to low, and in the background it is there already.
        self.set_low_memory(false);
        self.set_low_memory(true);
        self.trims += 1;
        let (proxy, trims) = (self.proxy.clone(), self.trims);
        thread::spawn(move || {
            thread::sleep(TRIM_TIME);
            let _ = proxy.send_event(AppEvent::Trimmed(trims));
        });
        self.quick_trims = if self.last_trim.elapsed() < TRIM_BUSY_CALM {
            self.quick_trims + 1
        } else {
            0
        };
        self.last_trim = Instant::now();
        self.due_since = None;
        self.check_trim_in(look_every);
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
        let is_visible =
            self.dock.is_some() && !dock::hidden(&self.data_dir).contains(&dock::WEATHER_CARD);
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
                Some(file) => avatar.download(&file).map(|()| true),
                None => Ok(false),
            };
            let _ = proxy.send_event(AppEvent::AvatarSaved(result));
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
        #[cfg(target_os = "windows")]
        {
            use tao::platform::windows::WindowExtWindows;
            self.window.hwnd()
        }
        #[cfg(not(target_os = "windows"))]
        0
    }

    fn export(&self, pane: usize, password: String) {
        let owner = self.window_handle();
        let data_dir = self.data_dir.clone();
        let accounts_file = self.accounts_file.clone();
        let proxy = self.proxy.clone();
        thread::spawn(move || {
            let result = match dialogs::save_file(owner, dialogs::EXPORT, EXPORT_NAME) {
                Some(file) => accounts::load(&accounts_file)
                    .map_err(|e| format!("Could not read the saved accounts: {e}"))
                    .and_then(|accounts| backup::export(&data_dir, &file, &accounts, &password))
                    .map(|()| true),
                None => Ok(false),
            };
            let _ = proxy.send_event(AppEvent::Exported { pane, result });
        });
    }

    fn choose_backup(&self, pane: usize) {
        let owner = self.window_handle();
        let proxy = self.proxy.clone();
        thread::spawn(move || {
            let result = dialogs::open_file(owner, dialogs::EXPORT)
                .map(|file| backup::read(&file))
                .transpose();
            let _ = proxy.send_event(AppEvent::BackupRead { pane, result });
        });
    }

    fn on_backup_read(&mut self, pane: usize, result: Result<Option<Backup>, String>) {
        let status = match result {
            Ok(Some(backup)) if backup.has_accounts() => {
                self.pending_backup = Some((pane, backup));
                json!({ "locked": true })
            }
            Ok(Some(backup)) => return self.restore(pane, &backup, &[]),
            Ok(None) => json!({}),
            Err(e) => json!({ "error": e }),
        };
        self.call_page(pane, "__nebulaData", &status.to_string());
    }

    /// An empty password imports the settings and skips the accounts.
    fn unlock_backup(&mut self, pane: usize, password: String) {
        let Some((_, backup)) = self.pending_backup.take_if(|(owner, _)| *owner == pane) else {
            let status = json!({ "error": "Choose the file again." });
            return self.call_page(pane, "__nebulaData", &status.to_string());
        };
        if password.is_empty() {
            return self.restore(pane, &backup, &[]);
        }
        let proxy = self.proxy.clone();
        thread::spawn(move || {
            let result = backup.unlock(&password);
            let _ = proxy.send_event(AppEvent::BackupUnlocked {
                pane,
                backup,
                result,
            });
        });
    }

    /// Applies a backup straight away. Accounts are added to the ones already saved.
    fn restore(&mut self, pane: usize, backup: &Backup, accounts: &[accounts::Account]) {
        // Closed first, or it could still save its old notes and timer over the imported ones.
        // Opened again below, it starts with everything that was imported.
        self.close_dock();
        let mut result = backup.restore_settings(&self.data_dir);
        if result.is_ok() && !accounts.is_empty() {
            let merged = accounts::update(&self.accounts_file, |list| {
                for account in accounts {
                    let _ = accounts::add(list, &account.name, &account.email, &account.password);
                }
                Ok(())
            });
            match merged {
                Ok(list) => self.saved_accounts = list,
                Err(e) => {
                    result = Err(format!("Settings were imported, but not the accounts: {e}"))
                }
            }
        }

        self.zoom = saved_zoom(&self.data_dir);
        self.set_on_top(prefs::on_top(&self.data_dir));
        self.sync_tray();
        self.sync_badge();
        self.use_weather_place(places::saved(&self.data_dir, places::WEATHER_KEY));
        if dock::is_wanted(&self.data_dir) {
            self.open_dock();
        }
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
            Ok(()) => json!({ "done": "Imported." }),
            Err(e) => json!({ "error": e }),
        };
        self.call_page(pane, "__nebulaData", &status.to_string());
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
            updater::show_error(&format!("Nebula could not open another window: {e}"));
        }
    }

    /// Takes over what another window saved. Nothing here may tell the others in turn.
    fn on_news(&mut self, news: News, control_flow: &mut ControlFlow) {
        if news == News::Quit {
            *control_flow = ControlFlow::Exit;
            return;
        }
        if self.is_in_setup || self.is_wiped {
            return;
        }
        match news {
            News::Settings => self.load_settings(),
            News::Background => self.on_background_changed(),
            News::WeatherPlace => {
                self.use_weather_place(places::saved(&self.data_dir, places::WEATHER_KEY));
            }
            News::Cards => {
                if let Some(dock) = &self.dock {
                    dock.send_cards(&self.data_dir);
                }
            }
            News::Lock => {
                if lock::is_set(&self.data_dir) {
                    self.lock_window();
                }
            }
            // A hidden window asks by itself when it comes back.
            News::Unlock => {
                if self.window.is_visible() && self.is_locked() && lock::is_any_unlocked() {
                    lock::set_unlocked(true);
                    self.uncover();
                }
            }
            News::Quit => {}
        }
    }

    fn load_settings(&mut self) {
        let zoom = saved_zoom(&self.data_dir);
        if zoom != self.zoom {
            self.zoom = zoom;
            for pane in 0..self.panes.len() {
                self.zoom_pane(pane);
            }
            self.send_spans();
        }
        let on_top = prefs::on_top(&self.data_dir);
        if on_top != self.window.is_always_on_top() {
            self.set_on_top(on_top);
        }
        self.sync_tray();
        self.sync_badge();
        match (dock::is_wanted(&self.data_dir), self.dock.is_some()) {
            (true, false) => self.open_dock(),
            (false, true) => self.close_dock(),
            _ => {}
        }
        self.move_dock(dock::side(&self.data_dir));
        if let Some(dock) = &self.dock {
            dock.send_cursor(&self.data_dir);
            let font = js_string(&prefs::font(&self.data_dir));
            dock.call("__nebulaSetFont", &font);
            let hidden = json!(dock::hidden(&self.data_dir));
            dock.call("__nebulaSetHidden", &hidden.to_string());
            let clock = dock::clock_json(&self.data_dir);
            dock.call("__nebulaClock", &clock.to_string());
        }
        self.send_dock_units();
        self.send_dock_blur();
        self.send_dock_idle();
        self.sync_weather();
        for pane in 0..self.panes.len() {
            self.sync_pane(pane);
        }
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

    fn answer_update(&mut self, pane: usize, is_wanted: bool, control_flow: &mut ControlFlow) {
        self.update.is_wanted = is_wanted;
        if !is_wanted {
            // Do not ask again when the page reloads.
            self.update.offer = None;
            return;
        }
        self.update.view = Some(self.states[pane].view);
        if self.update.installed.is_some() {
            return self.install_update(control_flow);
        }
        if !self.update.is_downloading {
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
                self.proxy.clone(),
            ) {
                Ok(dock) => self.dock = Some(dock),
                Err(e) => eprintln!("could not open the dock: {e}"),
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

    fn set_dock(&mut self, source_pane: usize, is_on: bool) {
        report("the dock setting", dock::save(&self.data_dir, is_on));
        if is_on {
            self.open_dock();
        } else {
            self.close_dock();
        }
        self.sync_other_panes(source_pane);
    }

    /// Leaves out every look, or puts the saved ones back. None of them is changed.
    fn set_performance(&mut self, is_on: bool) {
        report(
            "the performance setting",
            prefs::set_switch(&self.data_dir, prefs::PERFORMANCE_KEY, is_on),
        );
        if dock::is_wanted(&self.data_dir) {
            self.open_dock();
        } else {
            self.close_dock();
        }
        self.on_background_changed();
        for pane in 0..self.panes.len() {
            self.sync_pane(pane);
        }
        siblings::tell(News::Settings);
        siblings::tell(News::Background);
    }

    pub fn close_dock(&mut self) {
        self.dock = None;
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
        self.send_dock_maximized();
        self.send_dock_units();
        self.send_dock_blur();
        self.send_background(BackgroundTarget::Dock);
        self.send_spans();
        self.send_dock_idle();
    }

    /// Opens a second client beside the first, unless there already is one.
    fn split(&mut self, retries_left: u32) {
        // Setup or the lock may have been opened between retries.
        if self.is_in_setup || self.is_covered() || self.panes.len() != 1 {
            return;
        }
        self.show_all_panes();
        let view_number = self.next_view();
        let mut context = WebContext::new(Some(profile_dir(&self.data_dir, 1)));
        let built = pane::build_discord(
            &self.window,
            &mut context,
            &self.page_scripts(1),
            background_color(&self.data_dir),
            pane::Client {
                view: view_number,
                is_split: true,
                url: pane::DISCORD_URL,
                first_script: None,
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
                let proxy = self.proxy.clone();
                thread::spawn(move || {
                    thread::sleep(OPEN_RETRY_DELAY);
                    let _ = proxy.send_event(AppEvent::RetrySplit {
                        retries_left: retries_left - 1,
                    });
                });
            }
            Err(e) => eprintln!("could not split the window: {e}"),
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
        let Some(view) = self.panes.get(pane) else {
            return;
        };
        let was_adding = matches!(request, accounts::Request::Add { .. });
        let changed = match request {
            // Read again, as another running copy may have changed it.
            accounts::Request::List => accounts::load(&self.accounts_file)
                .map_err(|e| format!("Could not read the saved accounts: {e}")),
            accounts::Request::Add {
                name,
                email,
                password,
            } => accounts::update(&self.accounts_file, |list| {
                accounts::add(list, &name, &email, &password)?;
                Ok(())
            }),
            accounts::Request::Remove { id } => accounts::update(&self.accounts_file, |list| {
                accounts::remove(list, &id);
                Ok(())
            }),
            accounts::Request::LoginPage => {
                let is_login = view.url().is_ok_and(|url| links::is_login_page(&url));
                let login = self.states[pane]
                    .login
                    .take_if(|login| is_login && login.is_open);
                if let Some(PendingLogin { account, .. }) = login {
                    let credentials =
                        json!({ "email": account.email, "password": account.password });
                    run_script(Some(view), &format!("window.__nebulaFill({credentials});"));
                }
                return;
            }
            accounts::Request::Switch { id, vencord } => {
                let Some(account) = self.saved_accounts.iter().find(|a| a.id == id) else {
                    return;
                };
                let state = &mut self.states[pane];
                if let Some(login) = state.login.as_mut().filter(|login| !login.is_open) {
                    // Another account was picked while the page was being signed out.
                    login.account = account.clone();
                    return;
                }
                state.login = Some(PendingLogin {
                    account: account.clone(),
                    vencord,
                    is_open: false,
                });
                let number = state.view;
                // The other windows share this login. Left open, they would save emptied data.
                siblings::tell(News::Quit);
                self.call_page(pane, "__nebulaVencordStop", "");
                self.vencord_writer.flush();
                if let Err(e) = view.clear_all_browsing_data() {
                    eprintln!("could not clear browsing data: {e}");
                }
                let proxy = self.proxy.clone();
                thread::spawn(move || {
                    thread::sleep(SIGN_OUT_DELAY);
                    let _ = proxy.send_event(AppEvent::LoadLogin { view: number });
                });
                return;
            }
        };

        let error = match changed {
            Ok(list) => {
                self.saved_accounts = list;
                None
            }
            Err(e) => Some(e),
        };
        let status = json!({ "added": was_adding && error.is_none(), "error": error });
        let list = accounts::public_json(&self.saved_accounts);
        run_script(
            self.panes.get(pane),
            &format!(
                "window.__nebulaSetAccounts(Object.assign({status}, {{ accounts: {list} }}));"
            ),
        );
    }

    /// Opens the login page in a new view. The page that asked for the switch is closed, along
    /// with its scripts and its hold on any window it opened, so none of them see the login.
    fn open_login(&mut self, old_view: u64) {
        let Some(index) = self.pane_of(old_view) else {
            return;
        };
        let Some(mut login) = self.states[index].login.take_if(|login| !login.is_open) else {
            return;
        };
        let first_script = login.vencord.take().map(|s| pane::restore_vencord(&s));
        let bounds = self.pane_bounds(index, self.panes.len());
        let scripts = self.page_scripts(index);
        let view_number = self.next_view();
        let built = pane::build_discord(
            &self.window,
            &mut self.contexts[index],
            &scripts,
            background_color(&self.data_dir),
            pane::Client {
                view: view_number,
                is_split: index > 0,
                url: pane::LOGIN_URL,
                first_script,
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
                eprintln!("could not open the login page: {e}");
                self.open_in_pane(index, pane::LOGIN_URL);
            }
        }
    }

    /// Installs the downloaded update, unless that is done already, and restarts into it. If it
    /// cannot start, the version before it is put back, and trying again downloads it again.
    fn install_update(&mut self, control_flow: &mut ControlFlow) {
        let exe = match self.update.installed.take() {
            Some(exe) => exe,
            None => match updater::install(&self.data_dir) {
                Ok(exe) => exe,
                Err(e) => return self.show_update_error(&e),
            },
        };
        // The new version reads the copy of Vencord's data as soon as it starts.
        self.vencord_writer.flush();
        match setup::launch(&exe) {
            Ok(()) => {
                // Every window has to move to the new version.
                siblings::tell(News::Quit);
                *control_flow = ControlFlow::Exit;
            }
            Err(e) => {
                let error = match updater::rollback(&exe) {
                    Ok(()) => format!("The previous version was put back, as Nebula {e}"),
                    Err(back) => {
                        self.update.installed = Some(exe);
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
    fn wipe(&mut self, pane: usize) {
        let data_dir = self.data_dir.clone();
        let proxy = self.proxy.clone();
        thread::spawn(move || {
            let result = wipe::command(&data_dir);
            let _ = proxy.send_event(AppEvent::WipeCommand { pane, result });
        });
    }

    fn save_vencord_data(&self, pane: usize, copy: &str) {
        if self.states[pane].is_signing_out() {
            return;
        }
        self.vencord_writer
            .save(profile_dir(&self.data_dir, pane), copy.to_owned());
    }

    fn show_wipe_command(&mut self, pane: usize, result: Result<String, String>) {
        match result {
            Ok(command) => {
                siblings::tell(News::Quit);
                self.is_wiped = true;
                // The copy of Vencord's data stays until the command is run, which deletes it too.
                self.vencord_writer.close();
                for pane in 0..self.panes.len() {
                    self.call_page(pane, "__nebulaVencordStop", "");
                }
                if let Err(e) = startup::set_enabled(false) {
                    eprintln!("{e}");
                }
                let dock_view = self.dock.as_ref().map(|dock| &dock.view);
                for view in self.panes.iter().chain(dock_view) {
                    if let Err(e) = view.clear_all_browsing_data() {
                        eprintln!("could not clear browsing data: {e}");
                    }
                }
                self.call_page(pane, "__nebulaWipeReady", &js_string(&command));
            }
            Err(e) => {
                run_script(
                    self.panes.get(pane),
                    "window.__nebulaWipeFailed && window.__nebulaWipeFailed();",
                );
                updater::show_error(&format!("Nebula could not prepare the wipe: {e}"));
            }
        }
    }

    fn restart_setup(&mut self) {
        if let Err(e) = setup::reopen(&self.data_dir) {
            eprintln!("could not restart setup: {e}");
            return;
        }
        // Setup may move the program the other windows run from.
        siblings::tell(News::Quit);
        // Setup has no way to leave full screen.
        self.leave_fullscreen();
        // Setup takes the whole window: close the dock and any second client.
        self.dock = None;
        self.weather.set_visible(false, &self.proxy);
        self.close_other_panes();

        let bounds = self.pane_bounds(0, 1);
        let view_number = self.next_view();
        let built = pane::build_setup(
            &self.window,
            &mut self.contexts[0],
            view_number,
            &self.data_dir,
            background_color(&self.data_dir),
            self.proxy.clone(),
            bounds,
        );
        match built {
            Ok(view) => {
                self.is_in_setup = true;
                self.replace_pane(0, view, PaneState::new(view_number));
                self.is_page_ready = false;
                self.pending_backup = None;
                self.installed_exe = None;
            }
            Err(e) => {
                eprintln!("could not open setup: {e}");
                self.layout();
            }
        }
    }

    fn is_locked(&self) -> bool {
        self.awaits_cover
            || self
                .cover
                .as_ref()
                .is_some_and(|cover| cover.mode == lock::Mode::Unlock)
    }

    /// Whether the lock screen is there, for whatever reason, or should be.
    fn is_covered(&self) -> bool {
        self.cover.is_some() || self.awaits_cover
    }

    /// Hides Discord behind the lock screen. Calls in it keep running.
    fn cover(&mut self, mode: lock::Mode) -> Result<(), String> {
        if self.is_locked() && !self.awaits_cover {
            return Ok(());
        }
        self.show_all_panes();
        for view in &self.panes {
            let _ = view.set_visible(false);
        }
        self.cover = None;
        // Also stays like this if the lock screen cannot be made, so Discord stays hidden.
        self.awaits_cover = mode == lock::Mode::Unlock;
        if self.window.is_minimized() {
            self.send_dock_locked();
            return Ok(());
        }
        let number = self.next_view();
        let config = lock::page_config(&self.data_dir, mode, self.has_background);
        let background = background_color(&self.data_dir);
        let bounds = self.pane_bounds(0, 1);
        let mut context = WebContext::new(Some(self.data_dir.clone()));
        let built = open_with_retries(|| {
            pane::build_lock(
                &self.window,
                &mut context,
                number,
                &config,
                background,
                self.proxy.clone(),
                bounds,
            )
        });
        match built {
            Ok(view) => {
                self.awaits_cover = false;
                self.cover = Some(Cover {
                    view,
                    _context: context,
                    number,
                    mode,
                    is_busy: false,
                    is_passed: false,
                    is_resetting: false,
                });
                self.send_dock_locked();
                self.layout();
                if self.window.is_focused() {
                    self.focus_view();
                }
                Ok(())
            }
            Err(e) => Err(webview_error(&e)),
        }
    }

    fn uncover(&mut self) {
        self.cover = None;
        self.awaits_cover = false;
        for view in &self.panes {
            let _ = view.set_visible(true);
        }
        self.send_dock_locked();
        self.layout();
        if self.window.is_focused() {
            self.focus_view();
        }
    }

    fn send_dock_locked(&self) {
        if let Some(dock) = &self.dock {
            dock.call("__nebulaLocked", &self.is_covered().to_string());
        }
    }

    /// Locks every window, or lets the user choose a PIN first.
    fn lock(&mut self) {
        if !lock::is_set(&self.data_dir) {
            return self.set_up_lock(lock::Mode::Set);
        }
        self.lock_window();
        siblings::tell(News::Lock);
    }

    fn lock_window(&mut self) {
        lock::set_unlocked(false);
        if let Err(e) = self.cover(lock::Mode::Unlock) {
            // Discord stays hidden. Only the window's taskbar menu is left then.
            updater::show_error(&e);
        }
    }

    fn set_up_lock(&mut self, mode: lock::Mode) {
        // The page may not know yet what another window changed.
        if lock::is_set(&self.data_dir) != (mode != lock::Mode::Set) {
            return self.sync_settings();
        }
        if let Err(e) = self.cover(mode) {
            self.uncover();
            updater::show_error(&e);
        }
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
                self.send_edges();
                self.send_spans();
            }
            "cover:done" if cover.is_passed => self.uncover(),
            "cover:cancel" if cover.mode != lock::Mode::Unlock && !cover.is_busy => self.uncover(),
            "cover:reset" if cover.mode == lock::Mode::Unlock && !cover.is_busy => {
                cover.is_busy = true;
                cover.is_resetting = true;
                self.start_reset();
            }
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
                    if cover.mode != lock::Mode::Set || !lock::is_valid_pin(pin) {
                        return;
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
        if let lock::Check::Wrong { wait } = result {
            return cover.call("__nebulaWrong", &wait.to_string());
        }
        match cover.mode {
            lock::Mode::Unlock => {
                cover.is_passed = true;
                cover.call("__nebulaPassed", "");
                lock::set_unlocked(true);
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
            lock::Mode::Set => {}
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

    /// For a forgotten PIN. Whoever does this must not get at what the lock kept private, so it
    /// signs out of Discord and removes the saved accounts and notes before the PIN.
    fn start_reset(&self) {
        // The other windows share this login. Left open, they would save emptied data.
        siblings::tell(News::Quit);
        for pane in 0..self.panes.len() {
            self.call_page(pane, "__nebulaVencordFlush", "window.__nebulaVencordStop");
        }
        self.reset_later(ResetStep::Clear, VENCORD_FLUSH_DELAY);
    }

    fn reset_later(&self, step: ResetStep, delay: Duration) {
        let proxy = self.proxy.clone();
        thread::spawn(move || {
            thread::sleep(delay);
            let _ = proxy.send_event(AppEvent::ResetLock(step));
        });
    }

    fn reset_lock(&mut self, step: ResetStep, control_flow: &mut ControlFlow) {
        if !self.cover.as_ref().is_some_and(|cover| cover.is_resetting) {
            return;
        }
        let result = match step {
            ResetStep::Clear => self.clear_private_data(),
            ResetStep::Restart => lock::reset(&self.data_dir)
                .map_err(|e| e.to_string())
                .and_then(|()| std::env::current_exe().map_err(|e| e.to_string()))
                .and_then(|exe| setup::launch(&exe)),
        };
        match (result, step) {
            (Ok(()), ResetStep::Clear) => self.reset_later(ResetStep::Restart, SIGN_OUT_DELAY),
            (Ok(()), ResetStep::Restart) => *control_flow = ControlFlow::Exit,
            (Err(e), _) => {
                if let Some(cover) = &mut self.cover {
                    cover.is_busy = false;
                    cover.is_resetting = false;
                    let error = js_string(&format!("The lock could not be reset: {e}"));
                    cover.call("__nebulaLockError", &error);
                }
            }
        }
    }

    /// Signs every client out. Vencord's data is put back from Nebula's copy.
    fn clear_private_data(&self) -> Result<(), String> {
        for pane in 0..self.panes.len() {
            self.call_page(pane, "__nebulaVencordStop", "");
        }
        self.vencord_writer.flush();
        for view in &self.panes {
            view.clear_all_browsing_data().map_err(|e| e.to_string())?;
        }
        // The second client's login is still there while it is closed.
        let closed = profile_dir(&self.data_dir, 1).join("EBWebView");
        if self.panes.len() == 1 && closed.exists() {
            fs::remove_dir_all(closed).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// The search waits for the network, so it happens off the UI thread.
    fn search_places(&self, pane: usize, request: &str) {
        let request = request.to_owned();
        let proxy = self.proxy.clone();
        thread::spawn(move || {
            if let Some(answer) = places::answer(&request) {
                let _ = proxy.send_event(AppEvent::PlacesFound { pane, answer });
            }
        });
    }

    /// Installing runs PowerShell, so it happens off the UI thread.
    fn finish_setup(&self, json: &str) {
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

    fn on_setup_finished(&mut self, result: Result<PathBuf, String>) {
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
        match setup::launch(exe) {
            Ok(()) => *control_flow = ControlFlow::Exit,
            Err(e) => {
                updater::show_error(&format!(
                    "Nebula is installed, but could not be opened: {e}"
                ));
            }
        }
    }
}
