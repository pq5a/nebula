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
use wry::{WebContext, WebView, RGBA};

use crate::{
    accounts,
    dock::{self, Dock},
    message::{PageMessage, WindowCommand},
    pane, prefs, setup, themes, updater, userdata, vencord,
    weather::Weather,
    wipe, APP_NAME,
};

/// Browser profile folder of the right-hand pane, so it has its own login.
const RIGHT_PANE_PROFILE: &str = "right-pane";
/// Gives Discord time to forget the old session before the login page loads.
const SIGN_OUT_DELAY: Duration = Duration::from_millis(1500);

#[derive(Debug)]
pub enum AppEvent {
    /// A message from the page in pane number `pane`.
    Page {
        pane: usize,
        body: String,
    },
    DockReady,
    Weather(String),
    LoadLogin {
        pane: usize,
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
    window: Window,
    data_dir: PathBuf,
    proxy: EventLoopProxy<AppEvent>,

    // Views are declared before their contexts so they are dropped first.
    panes: Vec<WebView>,
    contexts: Vec<WebContext>,
    dock: Option<Dock>,
    weather: Weather,
    scripts: Vec<String>,
    pane_idle: [bool; 2],
    is_maximized: bool,

    // Replayed to the dock whenever it opens.
    dock_profile: Option<String>,
    dock_weather: Option<String>,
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
            weather: Weather::default(),
            scripts,
            pane_idle: [false; 2],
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
            AppEvent::Page { pane, body } => {
                if let Some(message) = PageMessage::parse(&body) {
                    self.on_message(pane, message, control_flow);
                }
            }
            AppEvent::DockReady => self.fill_dock(),
            AppEvent::Weather(report) => {
                if let Some(dock) = &self.dock {
                    dock.call("__nebulaWeather", &report);
                }
                self.dock_weather = Some(report);
            }
            AppEvent::LoadLogin { pane: index } => {
                let is_pending = self
                    .pending_login
                    .as_ref()
                    .is_some_and(|(p, _)| *p == index);
                if let (true, Some(view)) = (is_pending, self.panes.get(index)) {
                    let _ = view.load_url(pane::LOGIN_URL);
                }
            }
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
            PageMessage::Split => self.split(),
            PageMessage::Idle(is_idle) => self.set_idle(pane, is_idle),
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

    /// The dock rests only when every Discord pane is in the background.
    fn set_idle(&mut self, pane: usize, is_idle: bool) {
        if let Some(slot) = self.pane_idle.get_mut(pane) {
            *slot = is_idle;
        }
        self.send_dock_idle();
    }

    fn send_dock_idle(&self) {
        if let Some(dock) = &self.dock {
            let all_idle = self.pane_idle[..self.panes.len()].iter().all(|idle| *idle);
            dock.call("__nebulaIdle", &all_idle.to_string());
        }
    }

    fn open_dock(&mut self) {
        if self.dock.is_none() {
            let background = background_color(&self.data_dir);
            match Dock::open(&self.window, &self.data_dir, background, self.proxy.clone()) {
                Ok(dock) => self.dock = Some(dock),
                Err(e) => eprintln!("could not open the dock: {e}"),
            }
        }
        if self.dock.is_some() {
            self.weather.set_visible(true, &self.proxy);
        }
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

    fn close_dock(&mut self) {
        self.dock = None;
        self.weather.set_visible(false, &self.proxy);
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
        self.send_dock_idle();
    }

    /// Opens a second client beside the first. Works once per launch.
    fn split(&mut self) {
        if self.panes.len() != 1 {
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
            Err(e) => eprintln!("could not split the window: {e}"),
        }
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
            } => match accounts::add(&mut self.saved_accounts, &name, &email, &password) {
                Ok(_) => {
                    was_added = true;
                    if let Err(e) = accounts::save(&self.accounts_file, &self.saved_accounts) {
                        eprintln!("could not save accounts: {e}");
                        error = Some("Could not save the account.");
                    }
                }
                Err(message) => error = Some(message),
            },
            accounts::Request::Remove { id } => {
                if accounts::remove(&mut self.saved_accounts, &id) {
                    if let Err(e) = accounts::save(&self.accounts_file, &self.saved_accounts) {
                        eprintln!("could not save accounts: {e}");
                        error = Some("Could not save the account list.");
                    }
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
            Some(view),
            &format!(
                "window.__nebulaSetAccounts(Object.assign({status}, {{ accounts: {list} }}));"
            ),
        );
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
