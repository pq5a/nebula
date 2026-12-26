//! The window, its panes and dock, and everything that happens to them.

use std::{
    path::{Path, PathBuf},
    sync::mpsc::Sender,
    thread,
    time::Duration,
};

use serde_json::{json, Value};
use tao::{
    dpi::LogicalSize,
    event::{Event, StartCause, WindowEvent},
    event_loop::{ControlFlow, EventLoop, EventLoopProxy},
    window::{Icon, Window, WindowBuilder},
};
use wry::{Rect, WebContext, WebView, RGBA};

use crate::{
    accounts, background,
    backup::{self, Backup},
    dialogs,
    dock::{self, Dock},
    flavor, foreground,
    lookup::{self, Avatar},
    message::{PageMessage, WindowCommand},
    pane,
    places::{self, Place},
    prefs, setup, themes, updater, userdata, vencord,
    weather::Weather,
    wipe, APP_NAME,
};

/// Browser profile folder of the right-hand pane, so it has its own login.
const RIGHT_PANE_PROFILE: &str = "right-pane";
/// Gives Discord time to forget the old session before the login page loads.
const SIGN_OUT_DELAY: Duration = Duration::from_millis(1500);
const EXPORT_NAME: &str = "nebula-export.json";
/// A second client that was just closed holds its profile for a moment, so opening it is retried.
const SPLIT_RETRY_DELAY: Duration = Duration::from_millis(150);
const SPLIT_RETRIES: u32 = 20;
/// Switching away briefly should not cost anything on the way back.
const LOW_MEMORY_DELAY: Duration = Duration::from_secs(20);

#[derive(Debug)]
pub enum AppEvent {
    /// A message from the page in pane number `pane`.
    Page {
        pane: usize,
        body: String,
    },
    DockReady,
    Weather(String),
    ForegroundChanged,
    /// Nebula has been in the background for a while since switch number `switch`.
    StillInBackground {
        switch: u32,
    },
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
        pane: usize,
    },
    RetrySplit {
        retries_left: u32,
    },
    UpdateFound(String),
    UpdateDownloaded,
    UpdateFailed(String),
    WipeCommand {
        pane: usize,
        result: Result<String, String>,
    },
    SetupFinished(Result<PathBuf, String>),
}

pub struct App {
    pub window: Window,
    pub data_dir: PathBuf,
    proxy: EventLoopProxy<AppEvent>,

    // Views are declared before their contexts so they are dropped first.
    pub panes: Vec<WebView>,
    contexts: Vec<WebContext>,
    pub dock: Option<Dock>,
    weather: Weather,
    scripts: Vec<String>,
    is_foreground: bool,
    /// Counts every switch to or from Nebula, so a late timer can tell it is out of date.
    foreground_switches: u32,
    has_background: bool,
    pending_backup: Option<Backup>,
    is_maximized: bool,

    // Replayed to the dock whenever it opens.
    dock_profile: Option<String>,
    pub dock_weather: Option<String>,
    dock_palette: Option<String>,

    is_in_setup: bool,
    installed_exe: Option<PathBuf>,

    saved_accounts: Vec<accounts::Account>,
    accounts_file: PathBuf,
    pending_login: Option<(usize, accounts::Account)>,

    update_answers: Sender<bool>,
    update_version: Option<String>,
    is_page_ready: bool,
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

fn background_color(data_dir: &Path) -> RGBA {
    themes::window_background(
        &themes::saved_theme(data_dir),
        themes::saved_custom(data_dir).as_ref(),
    )
}

impl App {
    pub fn new(
        event_loop: &EventLoop<AppEvent>,
        data_dir: PathBuf,
        icon: Option<Icon>,
    ) -> wry::Result<Self> {
        let proxy = event_loop.create_proxy();
        let background = background_color(&data_dir);
        let window = WindowBuilder::new()
            .with_title(APP_NAME)
            .with_decorations(false)
            .with_window_icon(icon)
            .with_background_color(background)
            .with_inner_size(LogicalSize::new(1280.0, 800.0))
            .with_min_inner_size(LogicalSize::new(640.0, 480.0))
            .build(event_loop)
            .expect("failed to create window");

        let is_in_setup = !setup::is_done(&data_dir);
        let dock_on = !is_in_setup && dock::saved(&data_dir);
        let scripts = pane::page_scripts(&data_dir, dock_on);
        if prefs::vencord(&data_dir) {
            vencord::spawn_update(data_dir.clone());
        }

        let mut context = WebContext::new(Some(data_dir.clone()));
        let bounds = pane::rects(&window, dock_on, 1).remove(0);
        let first_pane = if is_in_setup {
            pane::build_setup(
                &window,
                &mut context,
                &data_dir,
                background,
                proxy.clone(),
                bounds,
            )?
        } else {
            pane::build_discord(
                &window,
                &mut context,
                &scripts,
                background,
                0,
                proxy.clone(),
                bounds,
            )?
        };
        let old_profile_dir = data_dir.clone();
        thread::spawn(move || dock::remove_old_profile(&old_profile_dir));

        updater::remove_leftover();
        let update_answers = updater::spawn_check(data_dir.clone(), proxy.clone());

        let accounts_file = data_dir.join(accounts::FILE_NAME);
        let saved_accounts = accounts::load(&accounts_file);
        let mut app = Self {
            window,
            proxy,
            panes: vec![first_pane],
            contexts: vec![context],
            dock: None,
            weather: Weather::new(places::saved(&data_dir, places::WEATHER_KEY)),
            scripts,
            is_foreground: true,
            foreground_switches: 0,
            has_background: background::exists(&data_dir),
            pending_backup: None,
            is_maximized: false,
            dock_profile: None,
            dock_weather: None,
            dock_palette: None,
            is_in_setup,
            installed_exe: None,
            saved_accounts,
            accounts_file,
            pending_login: None,
            update_answers,
            update_version: None,
            is_page_ready: false,
            data_dir,
        };
        if dock_on {
            app.open_dock();
        }
        foreground::watch(app.proxy.clone());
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
                    self.window.request_redraw();
                }
                Event::WindowEvent { event, .. } => match event {
                    WindowEvent::CloseRequested => *control_flow = ControlFlow::Exit,
                    WindowEvent::Resized(_) => self.on_resized(),
                    WindowEvent::Focused(true) => self.focus_single_pane(),
                    _ => {}
                },
                Event::UserEvent(event) => self.on_event(event, control_flow),
                _ => {}
            }
        })
    }

    fn layout(&self) {
        // A minimized window has no size; keep the last layout until it returns.
        if self.window.inner_size().width == 0 {
            return;
        }
        let bounds = pane::rects(&self.window, self.dock.is_some(), self.panes.len());
        for (view, bounds) in self.panes.iter().zip(bounds) {
            let _ = view.set_bounds(bounds);
        }
        if let Some(dock) = &self.dock {
            let _ = dock.view.set_bounds(pane::dock_rect(&self.window));
        }
        self.send_spans();
    }

    /// Tells every view which part of the window it covers, so one picture runs across them all.
    fn send_spans(&self) {
        if !self.has_background {
            return;
        }
        let scale = self.window.scale_factor();
        let width = f64::from(self.window.inner_size().width) / scale;
        let span = |bounds: &Rect| {
            let x = bounds.position.to_logical::<f64>(scale).x;
            json!({ "x": x, "width": width }).to_string()
        };
        let bounds = pane::rects(&self.window, self.dock.is_some(), self.panes.len());
        for (pane, bounds) in bounds.iter().enumerate() {
            self.call_page(pane, "__nebulaSpan", &span(bounds));
        }
        if let Some(dock) = &self.dock {
            dock.call("__nebulaSpan", &span(&pane::dock_rect(&self.window)));
        }
    }

    /// Shows the saved picture, or none, in one pane.
    fn send_background(&self, pane: usize) {
        let image = background::load(&self.data_dir);
        self.call_page(pane, "__nebulaBackground", &json!(image).to_string());
    }

    fn send_dock_background(&self) {
        if let Some(dock) = &self.dock {
            let image = background::load(&self.data_dir);
            dock.call(
                "__nebulaBlur",
                &background::blur(&self.data_dir).to_string(),
            );
            dock.call("__nebulaBackground", &json!(image).to_string());
        }
    }

    fn on_background_changed(&mut self) {
        self.has_background = background::exists(&self.data_dir);
        for pane in 0..self.panes.len() {
            self.send_background(pane);
        }
        self.send_dock_background();
        self.send_spans();
    }

    fn on_resized(&mut self) {
        self.layout();
        let is_maximized = self.window.is_maximized();
        if is_maximized == self.is_maximized {
            return;
        }
        self.is_maximized = is_maximized;
        let script =
            format!("window.__nebulaMaximized && window.__nebulaMaximized({is_maximized});");
        for view in &self.panes {
            run_script(Some(view), &script);
        }
    }

    /// Child web views do not take keyboard focus back by themselves after Alt+Tab.
    fn focus_single_pane(&self) {
        if let [only] = self.panes.as_slice() {
            let _ = only.focus();
        }
    }

    fn on_event(&mut self, event: AppEvent, control_flow: &mut ControlFlow) {
        match event {
            AppEvent::Page { pane, body } => match PageMessage::parse(&body) {
                Some(message) => self.on_message(pane, message, control_flow),
                None if !self.is_in_setup => {
                    flavor::on_message(self, pane, &body, control_flow);
                }
                None => {}
            },
            AppEvent::DockReady => self.fill_dock(),
            AppEvent::Weather(report) => {
                if let Some(dock) = &self.dock {
                    dock.call("__nebulaWeather", &report);
                }
                self.dock_weather = Some(report);
            }
            AppEvent::ForegroundChanged => self.on_foreground_changed(),
            AppEvent::StillInBackground { switch } => {
                if !self.is_foreground && switch == self.foreground_switches {
                    self.set_low_memory(true);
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
            AppEvent::BackupRead { pane, result } => self.on_backup_read(pane, result),
            AppEvent::BackupUnlocked {
                pane,
                backup,
                result,
            } => match result {
                Ok(accounts) => self.restore(pane, &backup, &accounts),
                Err(e) => {
                    // Kept, so the password can be tried again.
                    self.pending_backup = Some(backup);
                    let status = json!({ "locked": true, "error": e });
                    self.call_page(pane, "__nebulaData", &status.to_string());
                }
            },
            AppEvent::LoadLogin { pane: index } => {
                let is_pending = self
                    .pending_login
                    .as_ref()
                    .is_some_and(|(p, _)| *p == index);
                if let (true, Some(view)) = (is_pending, self.panes.get(index)) {
                    let _ = view.load_url(pane::LOGIN_URL);
                }
            }
            AppEvent::RetrySplit { retries_left } => self.split(retries_left),
            AppEvent::UpdateFound(version) => {
                self.update_version = Some(version);
                if self.is_page_ready {
                    self.show_update_prompt();
                }
            }
            AppEvent::UpdateDownloaded => match updater::install(&self.data_dir) {
                Ok(exe) => match setup::launch(&exe) {
                    Ok(()) => *control_flow = ControlFlow::Exit,
                    Err(e) => {
                        updater::show_error(&format!("Nebula was updated, but {e}"));
                    }
                },
                Err(e) => updater::show_error(&format!("Nebula could not be updated: {e}")),
            },
            AppEvent::UpdateFailed(error) => run_script(
                self.panes.first(),
                &format!(
                    "window.__nebulaUpdateError && window.__nebulaUpdateError({});",
                    js_string(&error)
                ),
            ),
            AppEvent::WipeCommand { pane, result } => self.show_wipe_command(pane, result),
            AppEvent::SetupFinished(result) => self.on_setup_finished(result),
        }
    }

    fn on_message(&mut self, pane: usize, message: PageMessage, control_flow: &mut ControlFlow) {
        // The setup page only gets window controls and its own two messages.
        if self.is_in_setup {
            match message {
                PageMessage::Window(command) => self.on_window_command(command, control_flow),
                PageMessage::SetupFinish(choices) => self.finish_setup(choices),
                PageMessage::SetupClose => self.close_setup(control_flow),
                _ => {}
            }
            return;
        }

        let data_dir = self.data_dir.as_path();
        match message {
            PageMessage::Window(command) => self.on_window_command(command, control_flow),
            PageMessage::AppReady => self.on_page_ready(pane),
            PageMessage::Split => self.split(SPLIT_RETRIES),
            PageMessage::Unsplit => self.unsplit(pane),
            PageMessage::UpdateAnswer(wants_update) => {
                if !wants_update {
                    // Do not ask again when the page reloads.
                    self.update_version = None;
                }
                let _ = self.update_answers.send(wants_update);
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
            PageMessage::Throttle(is_on) => {
                report(
                    "the power setting",
                    prefs::set_switch(data_dir, "throttle", is_on),
                );
                self.sync_other_panes(pane);
                self.send_dock_idle();
            }
            PageMessage::Cursor(id) => {
                if let Some(id) = prefs::known_cursor(id) {
                    report("the cursor", userdata::set(data_dir, "cursor", id));
                    if let Some(dock) = &self.dock {
                        dock.call("__nebulaSetCursor", &js_string(id));
                    }
                    self.sync_other_panes(pane);
                }
            }
            PageMessage::HomeColor(id) => {
                if let Some(id) = prefs::known_home_color(id) {
                    report("the home colour", userdata::set(data_dir, "home-color", id));
                    self.sync_other_panes(pane);
                }
            }
            PageMessage::Dock(is_on) => self.set_dock(pane, is_on),
            PageMessage::HiddenWidgets(list) => {
                if let Some(hidden) = dock::parse_hidden(list) {
                    report(
                        "the widgets",
                        userdata::set(data_dir, dock::HIDDEN_KEY, &hidden.join(",")),
                    );
                    if let Some(dock) = &self.dock {
                        dock.call("__nebulaSetHidden", &json!(hidden).to_string());
                    }
                    self.sync_weather();
                    self.sync_other_panes(pane);
                }
            }
            PageMessage::BackgroundGet => {
                if self.has_background {
                    self.send_background(pane);
                    self.send_spans();
                }
            }
            PageMessage::BackgroundSet(image) => match background::save(data_dir, image) {
                Ok(()) => self.on_background_changed(),
                Err(e) => self.call_page(pane, "__nebulaBackgroundError", &js_string(&e)),
            },
            PageMessage::BackgroundClear => {
                report("the background", background::remove(data_dir));
                self.on_background_changed();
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
            PageMessage::PlaceSearch(request) => {
                let request = request.to_owned();
                let proxy = self.proxy.clone();
                thread::spawn(move || {
                    if let Some(answer) = places::answer(&request) {
                        let _ = proxy.send_event(AppEvent::PlacesFound { pane, answer });
                    }
                });
            }
            PageMessage::WeatherPlace(choice) => {
                let place = Place::parse(choice);
                if place.is_some() || choice == "auto" {
                    report(
                        "the weather location",
                        places::save(data_dir, places::WEATHER_KEY, place.as_ref()),
                    );
                    self.use_weather_place(place);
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
            PageMessage::ImportCancel => self.pending_backup = None,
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
            PageMessage::WipeAll => self.wipe(pane),
            PageMessage::WipeClose => *control_flow = ControlFlow::Exit,
            PageMessage::SetupRestart => self.restart_setup(),
            PageMessage::SetupFinish(_) | PageMessage::SetupClose => {}
        }
    }

    fn on_window_command(&mut self, command: WindowCommand, control_flow: &mut ControlFlow) {
        match command {
            WindowCommand::Drag => {
                let _ = self.window.drag_window();
            }
            WindowCommand::Minimize => self.window.set_minimized(true),
            WindowCommand::Maximize => self.window.set_maximized(!self.window.is_maximized()),
            WindowCommand::Close => *control_flow = ControlFlow::Exit,
        }
    }

    fn on_page_ready(&mut self, pane: usize) {
        // Nebula may have been sent to the back before the page could be told.
        self.on_foreground_changed();
        if pane == 0 {
            self.is_page_ready = true;
            self.show_update_prompt();
        }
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
        let is_foreground = foreground::is_foreground();
        if is_foreground == self.is_foreground {
            return;
        }
        self.is_foreground = is_foreground;
        self.foreground_switches = self.foreground_switches.wrapping_add(1);
        if is_foreground {
            self.set_low_memory(false);
        } else {
            let switch = self.foreground_switches;
            let proxy = self.proxy.clone();
            thread::spawn(move || {
                thread::sleep(LOW_MEMORY_DELAY);
                let _ = proxy.send_event(AppEvent::StillInBackground { switch });
            });
        }
        for pane in 0..self.panes.len() {
            self.send_foreground(pane);
        }
        self.send_dock_idle();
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
        let accounts = self.saved_accounts.clone();
        let proxy = self.proxy.clone();
        thread::spawn(move || {
            let result = match dialogs::save_file(owner, dialogs::EXPORT, EXPORT_NAME) {
                Some(file) => backup::export(&data_dir, &file, &accounts, &password).map(|()| true),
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
                self.pending_backup = Some(backup);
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
        let Some(backup) = self.pending_backup.take() else {
            return;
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
        let mut result = backup.restore_settings(&self.data_dir);
        if result.is_ok() && !accounts.is_empty() {
            let mut merged = self.saved_accounts.clone();
            for account in accounts {
                let _ = accounts::add(
                    &mut merged,
                    &account.name,
                    &account.email,
                    &account.password,
                );
            }
            result = accounts::save(&self.accounts_file, &merged)
                .map_err(|e| format!("Settings were imported, but not the accounts: {e}"));
            if result.is_ok() {
                self.saved_accounts = merged;
            }
        }

        self.use_weather_place(places::saved(&self.data_dir, places::WEATHER_KEY));
        // Reopened, so it starts with the imported order, cursor and clock.
        self.close_dock();
        if dock::saved(&self.data_dir) {
            self.open_dock();
        }
        for pane in 0..self.panes.len() {
            self.sync_pane(pane);
        }
        let status = match result {
            Ok(()) => json!({ "done": "Imported." }),
            Err(e) => json!({ "error": e }),
        };
        self.call_page(pane, "__nebulaData", &status.to_string());
    }

    fn sync_other_panes(&self, source: usize) {
        for pane in (0..self.panes.len()).filter(|pane| *pane != source) {
            self.sync_pane(pane);
        }
    }

    fn show_update_prompt(&self) {
        if let Some(version) = &self.update_version {
            let info = json!({ "version": version, "current": env!("CARGO_PKG_VERSION") });
            run_script(
                self.panes.first(),
                &format!("window.__nebulaUpdate && window.__nebulaUpdate({info});"),
            );
        }
    }

    pub fn send_dock_idle(&self) {
        if let Some(dock) = &self.dock {
            let is_idle = !self.is_foreground && prefs::throttle(&self.data_dir);
            dock.call("__nebulaIdle", &is_idle.to_string());
        }
    }

    pub fn open_dock(&mut self) {
        if self.dock.is_none() {
            let background = background_color(&self.data_dir);
            match Dock::open(&self.window, &self.data_dir, background, self.proxy.clone()) {
                Ok(dock) => self.dock = Some(dock),
                Err(e) => eprintln!("could not open the dock: {e}"),
            }
        }
        self.sync_weather();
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

    pub fn close_dock(&mut self) {
        self.dock = None;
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
        self.send_dock_background();
        self.send_spans();
        self.send_dock_idle();
    }

    /// Opens a second client beside the first, unless there already is one.
    fn split(&mut self, retries_left: u32) {
        // Setup may have been opened between retries.
        if self.is_in_setup || self.panes.len() != 1 {
            return;
        }
        let bounds = pane::rects(&self.window, self.dock.is_some(), 2).remove(1);
        let mut context = WebContext::new(Some(self.data_dir.join(RIGHT_PANE_PROFILE)));
        let built = pane::build_discord(
            &self.window,
            &mut context,
            &self.scripts,
            background_color(&self.data_dir),
            1,
            self.proxy.clone(),
            bounds,
        );
        match built {
            Ok(view) => {
                let _ = view.focus();
                self.contexts.push(context);
                self.panes.push(view);
                self.layout();
            }
            Err(_) if retries_left > 0 => {
                let proxy = self.proxy.clone();
                thread::spawn(move || {
                    thread::sleep(SPLIT_RETRY_DELAY);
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
        self.panes.truncate(1);
        self.contexts.truncate(1);
        self.pending_login.take_if(|(p, _)| *p == pane);
        self.layout();
        self.focus_single_pane();
        // The closed client may have been previewing a theme in the dock.
        self.sync_pane(0);
    }

    fn on_account(&mut self, pane: usize, request: accounts::Request) {
        let Some(view) = self.panes.get(pane) else {
            return;
        };
        let mut error = None;
        let mut was_added = false;
        match request {
            accounts::Request::List => {}
            accounts::Request::LoginPage => {
                if let Some((_, account)) = self.pending_login.take_if(|(p, _)| *p == pane) {
                    let credentials =
                        json!({ "email": account.email, "password": account.password });
                    run_script(Some(view), &format!("window.__nebulaFill({credentials});"));
                }
                return;
            }
            accounts::Request::Add {
                name,
                email,
                password,
            } => {
                let mut changed = self.saved_accounts.clone();
                match accounts::add(&mut changed, &name, &email, &password) {
                    Ok(_) if self.store_accounts(changed) => was_added = true,
                    Ok(_) => error = Some("Could not save the account."),
                    Err(message) => error = Some(message),
                }
            }
            accounts::Request::Remove { id } => {
                let mut changed = self.saved_accounts.clone();
                if accounts::remove(&mut changed, &id) && !self.store_accounts(changed) {
                    error = Some("Could not save the account list.");
                }
            }
            accounts::Request::Switch { id } => {
                let Some(account) = self.saved_accounts.iter().find(|a| a.id == id) else {
                    return;
                };
                self.pending_login = Some((pane, account.clone()));
                if let Err(e) = view.clear_all_browsing_data() {
                    eprintln!("could not clear browsing data: {e}");
                }
                let proxy = self.proxy.clone();
                thread::spawn(move || {
                    thread::sleep(SIGN_OUT_DELAY);
                    let _ = proxy.send_event(AppEvent::LoadLogin { pane });
                });
                return;
            }
        }

        let status = json!({ "error": error, "added": was_added });
        let list = accounts::public_json(&self.saved_accounts);
        run_script(
            self.panes.get(pane),
            &format!(
                "window.__nebulaSetAccounts(Object.assign({status}, {{ accounts: {list} }}));"
            ),
        );
    }

    /// Keeps the list only once it is on disk, so what is shown always matches the file.
    fn store_accounts(&mut self, accounts: Vec<accounts::Account>) -> bool {
        if let Err(e) = accounts::save(&self.accounts_file, &accounts) {
            eprintln!("could not save accounts: {e}");
            return false;
        }
        self.saved_accounts = accounts;
        true
    }

    /// Clears browser data now, then looks up the files in the background.
    fn wipe(&mut self, pane: usize) {
        let dock_view = self.dock.as_ref().map(|dock| &dock.view);
        for view in self.panes.iter().chain(dock_view) {
            if let Err(e) = view.clear_all_browsing_data() {
                eprintln!("could not clear browsing data: {e}");
            }
        }
        let data_dir = self.data_dir.clone();
        let proxy = self.proxy.clone();
        thread::spawn(move || {
            let result = wipe::command(&data_dir);
            let _ = proxy.send_event(AppEvent::WipeCommand { pane, result });
        });
    }

    fn show_wipe_command(&self, pane: usize, result: Result<String, String>) {
        match result {
            Ok(command) => run_script(
                self.panes.get(pane),
                &format!(
                    "window.__nebulaWipeReady && window.__nebulaWipeReady({});",
                    js_string(&command)
                ),
            ),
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
        // Setup takes the whole window: close the dock and any second client.
        self.dock = None;
        self.weather.set_visible(false, &self.proxy);
        self.panes.truncate(1);
        self.contexts.truncate(1);

        let bounds = pane::rects(&self.window, false, 1).remove(0);
        let built = pane::build_setup(
            &self.window,
            &mut self.contexts[0],
            &self.data_dir,
            background_color(&self.data_dir),
            self.proxy.clone(),
            bounds,
        );
        match built {
            Ok(view) => {
                self.panes[0] = view;
                self.is_in_setup = true;
                self.is_page_ready = false;
                self.pending_login = None;
                self.installed_exe = None;
            }
            Err(e) => eprintln!("could not open setup: {e}"),
        }
        self.layout();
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
