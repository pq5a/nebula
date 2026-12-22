#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

#[cfg(target_os = "windows")]
use tao::platform::windows::IconExtWindows;
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    window::{Icon, Window, WindowBuilder},
};
#[cfg(target_os = "windows")]
use wry::WebViewBuilderExtWindows;
use wry::{
    dpi::{PhysicalPosition, PhysicalSize},
    Rect, WebContext, WebView, WebViewBuilder,
};

use serde_json::json;

mod accounts;
mod dock;
mod glass;
mod setup;
mod themes;
mod updater;
mod vencord;
mod wipe;

const CHROME_SCRIPT: &str = include_str!("chrome.js");

const APP_NAME: &str = "Nebula";

// WebView2 (Chromium) switches. Background networking, component updates,
// sync and reporting are off, which cuts idle CPU, RAM and network use.
#[cfg(target_os = "windows")]
const WEBVIEW_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,MediaRouter,OptimizationHints \
    --disable-background-networking --disable-component-update --disable-sync \
    --disable-breakpad --metrics-recording-only --no-first-run --disable-default-apps";
#[cfg(not(target_os = "windows"))]
const WEBVIEW_ARGS: &str = "";
const DISCORD_URL: &str = "https://discord.com/app";
const LOGIN_URL: &str = "https://discord.com/login";
// Internal event from the switch timer. Page messages with this prefix are dropped.
const LOGIN_CONTINUE: &str = "internal:account-continue";
// Sent by the update thread once the new executable is staged and the user said yes.
const UPDATE_READY: &str = "internal:update-ready";
// Sent by the dock page once its script runs. Rust then sends the latest weather and profile.
const DOCK_READY: &str = "internal:dock-ready";
// Profile data for the dock. Its webview has its own data folder, so it cannot read Discord's.
const DOCK_PROFILE: &str = "dock";
// F12 in Discord sends this. The first one splits the window; later ones do nothing.
const SPLIT_REQUEST: &str = "split";
// Gap between the two panes after a split, in physical pixels. It shows the theme's background.
const SPLIT_GAP: u32 = 2;
// Profile folder (under the data folder) for the right pane. Its own folder means
// its own Discord login, so the two panes can be signed in to different accounts.
const RIGHT_PANE_PROFILE: &str = "right-pane";

// Hosts that stay inside the Nebula window. Everything else opens in Firefox.
const IN_APP_HOSTS: [&str; 2] = ["discord.com", "discordapp.com"];

// Resource ordinal of the icon embedded by build.rs (winres uses 1).
#[cfg(target_os = "windows")]
const APP_ICON_RESOURCE: u16 = 1;

fn data_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(APP_NAME)
}

// Create %APPDATA%\Nebula\no-vencord to start Nebula without Vencord.
fn vencord_enabled(data_dir: &Path) -> bool {
    !data_dir.join("no-vencord").exists()
}

// Returns the host part of an http(s) URL, without userinfo or port.
fn http_host(url: &str) -> Option<&str> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let host_port = authority.rsplit('@').next()?;
    host_port.split(':').next()
}

fn is_in_app(url: &str) -> bool {
    http_host(url).is_some_and(|host| {
        let host = host.to_ascii_lowercase();
        IN_APP_HOSTS
            .iter()
            .any(|allowed| host == *allowed || host.ends_with(&format!(".{allowed}")))
    })
}

fn is_web_url(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

// Finds firefox.exe in the standard install locations, falling back to PATH.
fn firefox_exe() -> PathBuf {
    ["PROGRAMFILES", "PROGRAMFILES(X86)", "LOCALAPPDATA"]
        .iter()
        .filter_map(std::env::var_os)
        .map(|base| PathBuf::from(base).join("Mozilla Firefox").join("firefox.exe"))
        .find(|path| path.exists())
        .unwrap_or_else(|| PathBuf::from("firefox.exe"))
}

// Opens an http(s) link as a new tab in Firefox. The URL is passed as a
// single argument (no shell), and only web URLs are forwarded.
fn open_in_firefox(url: &str) {
    if !is_web_url(url) {
        return;
    }
    let _ = Command::new(firefox_exe())
        .arg("-new-tab")
        .arg(url)
        .spawn();
}

// Window actions requested by the in-page title bar (src/chrome.js).
#[derive(Debug, PartialEq)]
enum WindowCommand {
    Drag,
    Minimize,
    Maximize,
    Close,
}

fn parse_command(msg: &str) -> Option<WindowCommand> {
    match msg {
        "drag" => Some(WindowCommand::Drag),
        "minimize" => Some(WindowCommand::Minimize),
        "maximize" => Some(WindowCommand::Maximize),
        "close" => Some(WindowCommand::Close),
        _ => None,
    }
}

// Low-power mode (10 FPS while tabbed out) is saved as "on" or "off". It is on
// unless the file says "off", so a missing or damaged file keeps the default.
fn throttle_path(data_dir: &Path) -> PathBuf {
    data_dir.join("throttle.txt")
}

fn parse_throttle(text: &str) -> bool {
    text.trim() != "off"
}

fn saved_throttle(data_dir: &Path) -> bool {
    fs::read_to_string(throttle_path(data_dir))
        .map_or(true, |s| parse_throttle(&s))
}

// The pointer style chosen in the settings menu (src/chrome.js), saved by id.
// "system" is the default, so a missing or damaged file keeps Windows' pointer.
const CURSORS: [&str; 5] = ["system", "cross", "dot", "ring", "corners"];

fn cursor_path(data_dir: &Path) -> PathBuf {
    data_dir.join("cursor.txt")
}

fn parse_cursor(text: &str) -> Option<&'static str> {
    let text = text.trim();
    CURSORS.iter().copied().find(|id| *id == text)
}

fn saved_cursor(data_dir: &Path) -> &'static str {
    let text = fs::read_to_string(cursor_path(data_dir)).unwrap_or_default();
    parse_cursor(&text).unwrap_or("system")
}

// Page messages reach the event loop as "pane<N>|<message>", so a reply (such as
// the account list) goes back to the pane that asked.
fn pane_message(pane: usize, body: &str) -> String {
    format!("pane{pane}|{body}")
}

fn split_pane_message(msg: &str) -> Option<(usize, &str)> {
    let (index, body) = msg.strip_prefix("pane")?.split_once('|')?;
    Some((index.parse().ok()?, body))
}

// Bounds for `count` panes in a window of the given physical size. One pane fills
// the window. Two panes are side by side, each half the width, with a gap between.
fn pane_bounds(width: u32, height: u32, count: usize) -> Vec<Rect> {
    let rect = |x: u32, w: u32| Rect {
        position: PhysicalPosition::new(x as i32, 0).into(),
        size: PhysicalSize::new(w, height).into(),
    };
    if count < 2 {
        return vec![rect(0, width)];
    }
    let left = width.saturating_sub(SPLIT_GAP) / 2;
    let right_x = left + SPLIT_GAP;
    vec![rect(0, left), rect(right_x, width.saturating_sub(right_x))]
}

// Width of the window left for the Discord panes: the whole window, less the dock when it is on.
fn content_width(window: &Window, dock_on: bool) -> u32 {
    let width = window.inner_size().width;
    let dock_px = if dock_on { dock_width_px(window) } else { 0 };
    width.saturating_sub(dock_px)
}

fn dock_width_px(window: &Window) -> u32 {
    (dock::WIDTH * window.scale_factor()).round() as u32
}

// The dock sits along the right edge, the full height of the window.
fn dock_rect(window: &Window) -> Rect {
    let size = window.inner_size();
    let px = dock_width_px(window).min(size.width);
    Rect {
        position: PhysicalPosition::new((size.width - px) as i32, 0).into(),
        size: PhysicalSize::new(px, size.height).into(),
    }
}

// Puts every pane and the dock (when it is open) in place. Called at startup,
// after a split, when the dock opens or closes, and on resize.
fn layout(window: &Window, panes: &[WebView], dock: Option<&WebView>) {
    let size = window.inner_size();
    let content = content_width(window, dock.is_some());
    for (pane, bounds) in panes
        .iter()
        .zip(pane_bounds(content, size.height, panes.len()))
    {
        let _ = pane.set_bounds(bounds);
    }
    if let Some(dock) = dock {
        let _ = dock.set_bounds(dock_rect(window));
    }
}

// Builds the right-side dock. It is a page of its own (src/dock.html) with its own
// data folder, and it reports when it is ready so Rust can send the latest data.
fn open_dock(
    window: &Window,
    data_dir: &Path,
    background: wry::RGBA,
    proxy: EventLoopProxy<String>,
) -> wry::Result<(WebContext, WebView)> {
    let mut context = WebContext::new(Some(data_dir.join(DOCK_PROFILE)));
    let webview = WebViewBuilder::with_web_context(&mut context)
        .with_html(dock::HTML)
        .with_bounds(dock_rect(window))
        .with_background_color(background)
        .with_ipc_handler(move |req| {
            if req.body().as_str() == DOCK_READY {
                let _ = proxy.send_event(DOCK_READY.to_string());
            }
        })
        .build_as_child(window)?;
    Ok((context, webview))
}

// Pushes the dock's latest data. The page ignores a call made before it has loaded,
// so the same data is sent again when it reports ready.
fn show_weather(dock: &WebView, json: &str) {
    let _ = dock.evaluate_script(&format!(
        "window.__nebulaWeather && window.__nebulaWeather({json});"
    ));
}

fn show_profile(dock: &WebView, json: &str) {
    let _ = dock.evaluate_script(&format!(
        "window.__nebulaProfile && window.__nebulaProfile({json});"
    ));
}

// The theme colors and glass choice from the page, so the dock matches the rest of Nebula
// even when nobody is signed in.
fn show_palette(dock: &WebView, json: &str) {
    let _ = dock.evaluate_script(&format!(
        "window.__nebulaPalette && window.__nebulaPalette({json});"
    ));
}

// Builds the first-run setup page in pane 0. Unlike Discord pages, it is our own
// HTML, so every message it sends is passed on (tagged with pane 0).
fn build_setup_pane(
    window: &Window,
    context: &mut WebContext,
    background: wry::RGBA,
    proxy: EventLoopProxy<String>,
    bounds: Rect,
) -> wry::Result<WebView> {
    // The setup page has no links, so it never navigates away.
    let defaults = json!({ "dir": setup::default_dir().display().to_string() });
    WebViewBuilder::with_web_context(context)
        .with_html(setup::HTML)
        .with_bounds(bounds)
        .with_background_color(background)
        // Same WebView2 switches as the Discord pages.
        .with_additional_browser_args(WEBVIEW_ARGS)
        .with_initialization_script(&format!("window.__nebulaSetup = {defaults};"))
        .with_navigation_handler(|_| true)
        .with_ipc_handler(move |req| {
            let body = req.into_body();
            let _ = proxy.send_event(pane_message(0, &body));
        })
        .build_as_child(window)
}

// The scripts every Discord pane gets: Nebula's chrome first, then Vencord when it is on.
// They carry the saved settings, so they are rebuilt after setup changes them.
fn page_scripts(data_dir: &Path, dock_on: bool) -> Vec<String> {
    let theme = themes::saved_theme(data_dir);
    let custom = themes::saved_custom(data_dir);
    let throttle = saved_throttle(data_dir);
    let cursor = saved_cursor(data_dir);
    let glass_on = glass::saved(data_dir);
    let chrome_script = format!(
        "window.__nebulaTheme = \"{theme}\";\nwindow.__nebulaCustom = {};\nwindow.__nebulaThrottle = {throttle};\nwindow.__nebulaCursor = \"{cursor}\";\nwindow.__nebulaDock = {dock_on};\nwindow.__nebulaGlass = {glass_on};\n{CHROME_SCRIPT}",
        themes::custom_json(custom.as_ref())
    );
    let mut scripts = vec![chrome_script];
    if vencord_enabled(data_dir) {
        // Use the last verified download if there is one, otherwise the copy
        // compiled into the executable. A new download applies on next launch.
        let bundle = vencord::load_cached(data_dir).unwrap_or_else(vencord::embedded);
        match vencord::init_script(&bundle) {
            Ok(script) => scripts.push(script),
            Err(e) => eprintln!("Vencord disabled: {e}"),
        }
    }
    scripts
}

// Builds one Discord pane as a child of the window, covering `bounds`. Each pane
// gets the same scripts, and its page messages are tagged with `pane`.
fn build_pane(
    window: &Window,
    context: &mut WebContext,
    scripts: &[String],
    background: wry::RGBA,
    pane: usize,
    proxy: EventLoopProxy<String>,
    bounds: Rect,
) -> wry::Result<WebView> {
    let mut builder = WebViewBuilder::with_web_context(context)
        .with_url(DISCORD_URL)
        .with_bounds(bounds)
        .with_background_color(background)
        // Replaces wry's default args, so its three default disabled features
        // are repeated here. The rest turn off background services Nebula
        // doesn't need (updates, sync, crash and usage reporting).
        .with_additional_browser_args(WEBVIEW_ARGS)
        // Links to other sites leave the app and open as a Firefox tab.
        .with_navigation_handler(|url| {
            if is_in_app(&url) || !is_web_url(&url) {
                true
            } else {
                open_in_firefox(&url);
                false
            }
        })
        // target="_blank" and window.open() never create a browser window.
        .with_new_window_req_handler(|url| {
            if is_in_app(&url) {
                true
            } else {
                open_in_firefox(&url);
                false
            }
        })
        // Title bar, settings and account messages. Only Discord pages may send them.
        .with_ipc_handler(move |req| {
            let from_discord = is_in_app(&req.uri().to_string());
            let body = req.into_body();
            if from_discord && !body.starts_with("internal:") {
                let _ = proxy.send_event(pane_message(pane, &body));
            }
        });

    #[cfg(debug_assertions)]
    {
        builder = builder.with_devtools(true);
    }

    for script in scripts {
        builder = builder.with_initialization_script(script);
    }
    builder.build_as_child(window)
}

fn main() -> wry::Result<()> {
    // Messages from the page (window commands, theme and account requests) are
    // handled on the event loop, which owns the window and webviews.
    let event_loop = EventLoopBuilder::<String>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    #[cfg(target_os = "windows")]
    let icon = Icon::from_resource(APP_ICON_RESOURCE, None).ok();
    #[cfg(not(target_os = "windows"))]
    let icon: Option<Icon> = None;

    let data_dir = data_dir();
    let theme = themes::saved_theme(&data_dir);
    let custom = themes::saved_custom(&data_dir);
    // Painted until Discord renders, so startup shows the theme, not white.
    let background = themes::window_background(&theme, custom.as_ref());

    let window = WindowBuilder::new()
        .with_title(APP_NAME)
        .with_decorations(false)
        .with_window_icon(icon)
        .with_background_color(background)
        .with_inner_size(LogicalSize::new(1280.0, 800.0))
        .with_min_inner_size(LogicalSize::new(640.0, 480.0))
        .build(&event_loop)
        .expect("failed to create window");

    // First run: show the setup page instead of Discord. The sidebar stays off
    // during setup, even if it was on before.
    let mut in_setup = !setup::is_done(&data_dir);
    let dock_on = !in_setup && dock::saved(&data_dir);
    let mut scripts = page_scripts(&data_dir, dock_on);
    if vencord_enabled(&data_dir) {
        vencord::spawn_update(data_dir.clone());
    }

    // The first pane starts as the whole window, less the dock if it is on. F12 later splits it (see SPLIT_REQUEST).
    let mut contexts = vec![WebContext::new(Some(data_dir.clone()))];
    let size = window.inner_size();
    let full = pane_bounds(content_width(&window, dock_on), size.height, 1).remove(0);
    let mut panes = vec![if in_setup {
        build_setup_pane(&window, &mut contexts[0], background, proxy, full)?
    } else {
        build_pane(&window, &mut contexts[0], &scripts, background, 0, proxy, full)?
    }];

    // The dock is a separate page, created only while it is on. Its data is
    // kept here so it can be sent again whenever the dock reports ready.
    let dock_file = dock::path(&data_dir);
    let mut dock_context: Option<WebContext> = None;
    let mut dock_view: Option<WebView> = None;
    let mut dock_profile: Option<String> = None;
    let mut dock_weather: Option<String> = None;
    let mut dock_palette: Option<String> = None;
    if dock_on {
        match open_dock(&window, &data_dir, background, event_loop.create_proxy()) {
            Ok((context, view)) => {
                dock_context = Some(context);
                dock_view = Some(view);
                dock::spawn_weather(event_loop.create_proxy());
            }
            Err(e) => eprintln!("could not open the dock: {e}"),
        }
        layout(&window, &panes, dock_view.as_ref());
    }

    // The update check starts only after everything is loaded, so it never delays startup.
    updater::remove_leftover();
    updater::spawn_check(data_dir.clone(), event_loop.create_proxy(), UPDATE_READY);

    let throttle_file = throttle_path(&data_dir);
    let accounts_file = data_dir.join(accounts::FILE_NAME);
    let mut saved_accounts = accounts::load(&accounts_file);
    // The account being switched to, and the pane that is switching. It is filled
    // in once that pane's Discord login page loads.
    let mut pending_login: Option<(usize, accounts::Account)> = None;
    let later_proxy = event_loop.create_proxy();

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;

        match event {
            Event::NewEvents(tao::event::StartCause::Init) => {
                layout(&window, &panes, dock_view.as_ref());
                window.request_redraw();
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => *control_flow = ControlFlow::Exit,
            // Keeps the panes in step with the window size, and keeps each title
            // bar's maximize/restore button in step with the window.
            Event::WindowEvent {
                event: WindowEvent::Resized(_),
                ..
            } => {
                layout(&window, &panes, dock_view.as_ref());
                for pane in &panes {
                    let _ = pane.evaluate_script(&format!(
                        "window.__nebulaMaximized && window.__nebulaMaximized({});",
                        window.is_maximized()
                    ));
                }
            }
            Event::UserEvent(msg) => {
                if msg == LOGIN_CONTINUE {
                    if let Some((pane, _)) = &pending_login {
                        if let Some(webview) = panes.get(*pane) {
                            let _ = webview.load_url(LOGIN_URL);
                        }
                    }
                } else if msg == UPDATE_READY {
                    match updater::install(&data_dir) {
                        Ok(exe) => {
                            let _ = std::process::Command::new(exe).spawn();
                            *control_flow = ControlFlow::Exit;
                        }
                        Err(e) => updater::show_error(&format!("Nebula could not be updated: {e}")),
                    }
                } else if msg == DOCK_READY {
                    if let Some(view) = &dock_view {
                        if let Some(json) = &dock_palette {
                            show_palette(view, json);
                        }
                        if let Some(json) = &dock_weather {
                            show_weather(view, json);
                        }
                        if let Some(json) = &dock_profile {
                            show_profile(view, json);
                        }
                    }
                } else if let Some(json) = msg.strip_prefix("internal:weather:") {
                    dock_weather = Some(json.to_string());
                    if let Some(view) = &dock_view {
                        show_weather(view, json);
                    }
                } else if let Some((pane, msg)) = split_pane_message(&msg) {
                    if msg == "setup:ready" {
                        eprintln!("setup page loaded");
                    } else if msg == "wipe:all" {
                        // The helper waits for this process to close, then deletes everything.
                        match wipe::start(&data_dir) {
                            Ok(()) => *control_flow = ControlFlow::Exit,
                            Err(e) => updater::show_error(&format!("Nebula could not wipe its data: {e}")),
                        }
                    } else if msg == "setup:restart" && !in_setup {
                        // The menu's "Restart set up". Accounts and saved settings are not
                        // touched; the setup page replaces Discord in pane 0 until Begin is pressed.
                        match setup::reopen(&data_dir) {
                            Ok(()) => {
                                in_setup = true;
                                pending_login = None;
                                dock_view = None;
                                dock_context = None;
                                let bg = themes::window_background(
                                    &themes::saved_theme(&data_dir),
                                    themes::saved_custom(&data_dir).as_ref(),
                                );
                                let size = window.inner_size();
                                let bounds = pane_bounds(content_width(&window, false), size.height, 1).remove(0);
                                match build_setup_pane(&window, &mut contexts[0], bg, later_proxy.clone(), bounds) {
                                    Ok(view) => panes[0] = view,
                                    Err(e) => eprintln!("could not open setup: {e}"),
                                }
                                layout(&window, &panes, dock_view.as_ref());
                            }
                            Err(e) => eprintln!("could not restart setup: {e}"),
                        }
                    } else if let Some(json) = msg.strip_prefix("setup:finish:").filter(|_| in_setup) {
                        let result = setup::parse_choices(json, themes::known_theme)
                            .and_then(|choices| {
                                setup::finish(&choices, &data_dir, themes::save_theme).map(|_| choices)
                            });
                        match result {
                            Ok(choices) => {
                                // Setup is done: load Discord with the new settings. The sidebar opens now, not during setup.
                                in_setup = false;
                                scripts = page_scripts(&data_dir, choices.sidebar);
                                let bg = themes::window_background(
                                    &themes::saved_theme(&data_dir),
                                    themes::saved_custom(&data_dir).as_ref(),
                                );
                                let size = window.inner_size();
                                let bounds = pane_bounds(content_width(&window, choices.sidebar), size.height, 1).remove(0);
                                match build_pane(&window, &mut contexts[0], &scripts, bg, 0, later_proxy.clone(), bounds) {
                                    Ok(view) => panes[0] = view,
                                    Err(e) => eprintln!("could not open Discord: {e}"),
                                }
                                if choices.sidebar {
                                    match open_dock(&window, &data_dir, bg, later_proxy.clone()) {
                                        Ok((context, view)) => {
                                            dock_context = Some(context);
                                            dock_view = Some(view);
                                            dock::spawn_weather(later_proxy.clone());
                                        }
                                        Err(e) => eprintln!("could not open the dock: {e}"),
                                    }
                                }
                                layout(&window, &panes, dock_view.as_ref());
                            }
                            Err(message) => {
                                // Show the problem on the setup page so the user can fix the choice.
                                if let Some(webview) = panes.get(0) {
                                    let text = serde_json::to_string(&message).unwrap_or_else(|_| "\"Setup failed.\"".into());
                                    let _ = webview.evaluate_script(&format!("window.__nebulaSetupError({text});"));
                                }
                            }
                        }
                    } else if let Some(id) = msg.strip_prefix("theme:") {
                        if themes::can_select(id, &data_dir) {
                            if let Err(e) = themes::save_theme(&data_dir, id) {
                                eprintln!("could not save theme: {e}");
                            }
                        }
                    } else if let Some(json) = msg.strip_prefix("custom:") {
                        // The page sends "theme:custom" right after this, so the saved colors exist by then.
                        if let Some(custom) = themes::parse_custom(json) {
                            if let Err(e) = themes::save_custom(&data_dir, &custom) {
                                eprintln!("could not save custom theme: {e}");
                            }
                        }
                    } else if let Some(json) = msg.strip_prefix("palette:") {
                        if let Some(clean) = themes::parse_palette(json) {
                            if let Some(view) = &dock_view {
                                show_palette(view, &clean);
                            }
                            dock_palette = Some(clean);
                        }
                    } else if let Some(value) = msg.strip_prefix("glass:") {
                        if value == "on" || value == "off" {
                            if let Err(e) = glass::save(&data_dir, value == "on") {
                                eprintln!("could not save the glass setting: {e}");
                            }
                        }
                    } else if let Some(value) = msg.strip_prefix("throttle:") {
                        match value {
                            "on" => {
                                let _ = fs::write(&throttle_file, "on");
                            }
                            "off" => {
                                let _ = fs::write(&throttle_file, "off");
                            }
                            _ => {}
                        }
                    } else if let Some(id) = msg.strip_prefix("cursor:") {
                        if let Some(id) = parse_cursor(id) {
                            if let Err(e) = fs::write(cursor_path(&data_dir), id) {
                                eprintln!("could not save cursor: {e}");
                            }
                        }
                    } else if let Some(value) = msg.strip_prefix("dock:") {
                        match value {
                            "on" => {
                                if dock_view.is_none() {
                                    match open_dock(&window, &data_dir, background, later_proxy.clone()) {
                                        Ok((context, view)) => {
                                            dock_context = Some(context);
                                            dock_view = Some(view);
                                        }
                                        Err(e) => eprintln!("could not open the dock: {e}"),
                                    }
                                }
                                dock::spawn_weather(later_proxy.clone());
                                if let Err(e) = fs::write(&dock_file, "on") {
                                    eprintln!("could not save the dock setting: {e}");
                                }
                                layout(&window, &panes, dock_view.as_ref());
                            }
                            "off" => {
                                // Dropping the webview closes it; the panes take the space back.
                                dock_view = None;
                                dock_context = None;
                                if let Err(e) = fs::write(&dock_file, "off") {
                                    eprintln!("could not save the dock setting: {e}");
                                }
                                layout(&window, &panes, None);
                            }
                            _ => {}
                        }
                    } else if let Some(json) = msg.strip_prefix("profile:") {
                        // Only the first pane's signed-in user is shown in the dock.
                        if pane == 0 {
                            if let Some(clean) = dock::clean_profile(json) {
                                if let Some(view) = &dock_view {
                                    show_profile(view, &clean);
                                }
                                dock_profile = Some(clean);
                            }
                        }
                    } else if msg == SPLIT_REQUEST {
                        // Only one split: once there are two panes, F12 does nothing.
                        if panes.len() == 1 {
                            let size = window.inner_size();
                            let content = content_width(&window, dock_view.is_some());
                            let right = pane_bounds(content, size.height, 2).remove(1);
                            let mut context = WebContext::new(Some(data_dir.join(RIGHT_PANE_PROFILE)));
                            match build_pane(
                                &window,
                                &mut context,
                                &scripts,
                                background,
                                1,
                                later_proxy.clone(),
                                right,
                            ) {
                                Ok(webview) => {
                                    contexts.push(context);
                                    panes.push(webview);
                                    layout(&window, &panes, dock_view.as_ref());
                                    let _ = panes[1].focus();
                                }
                                Err(e) => eprintln!("could not split the window: {e}"),
                            }
                        }
                    } else if let Some(request) = accounts::parse_request(msg) {
                        if let Some(webview) = panes.get(pane) {
                            handle_account(
                                request,
                                pane,
                                &mut saved_accounts,
                                &accounts_file,
                                &mut pending_login,
                                &later_proxy,
                                webview,
                            );
                        }
                    } else if let Some(cmd) = parse_command(msg) {
                        match cmd {
                            WindowCommand::Drag => {
                                let _ = window.drag_window();
                            }
                            WindowCommand::Minimize => window.set_minimized(true),
                            WindowCommand::Maximize => window.set_maximized(!window.is_maximized()),
                            WindowCommand::Close => *control_flow = ControlFlow::Exit,
                        }
                    }
                }
            }
            _ => {}
        }

        // Keep the window, panes and web contexts alive for the loop's lifetime.
        let _ = (&window, &panes, &contexts, &dock_view, &dock_context);
    });
}

// Runs an account request from the page, then sends the page the new list.
// `pane` is the pane that sent the request, and `webview` is that pane.
fn handle_account(
    request: accounts::Request,
    pane: usize,
    saved: &mut Vec<accounts::Account>,
    file: &Path,
    pending: &mut Option<(usize, accounts::Account)>,
    later: &EventLoopProxy<String>,
    webview: &WebView,
) {
    let mut error = None;
    let mut added = false;
    match request {
        accounts::Request::List => {}
        accounts::Request::LoginPage => {
            // The login form is showing in the pane that is switching. Fill it in, then submit it.
            if let Some((_, account)) = pending.take_if(|(switching, _)| *switching == pane) {
                let creds = json!({ "email": account.email, "password": account.password });
                let _ = webview.evaluate_script(&format!("window.__nebulaFill({creds});"));
            }
            return;
        }
        accounts::Request::Add {
            name,
            email,
            password,
        } => match accounts::add(saved, &name, &email, &password) {
            Ok(_) => {
                added = true;
                if let Err(e) = accounts::save(file, saved) {
                    eprintln!("could not save accounts: {e}");
                    error = Some("Could not save the account.");
                }
            }
            Err(message) => error = Some(message),
        },
        accounts::Request::Remove { id } => {
            if accounts::remove(saved, &id) {
                if let Err(e) = accounts::save(file, saved) {
                    eprintln!("could not save accounts: {e}");
                    error = Some("Could not save the account list.");
                }
            }
        }
        accounts::Request::Switch { id } => {
            // Sign the current session out, then open Discord's login page. The
            // page asks for the pending account, and its form gets filled in.
            // The webview has no localStorage, so sign out by clearing its browsing
            // data. WebView2 does that asynchronously, so the login page opens after
            // a short wait (see "internal:account-continue" in the event loop).
            if let Some(account) = saved.iter().find(|a| a.id == id) {
                *pending = Some((pane, account.clone()));
                if let Err(e) = webview.clear_all_browsing_data() {
                    eprintln!("could not clear browsing data: {e}");
                }
                let later = later.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(1500));
                    let _ = later.send_event(LOGIN_CONTINUE.to_owned());
                });
            }
            return;
        }
    }

    let list = accounts::public_json(saved);
    let error = serde_json::to_string(&error).unwrap_or_else(|_| "null".into());
    let _ = webview.evaluate_script(&format!(
        "window.__nebulaSetAccounts({{accounts:{list},error:{error},added:{added}}});"
    ));
}

#[cfg(test)]
mod tests {
    use super::{
        http_host, is_in_app, is_web_url, parse_command, parse_cursor, parse_throttle, WindowCommand,
    };

    #[test]
    fn throttle_is_on_unless_turned_off() {
        assert!(parse_throttle(""));
        assert!(parse_throttle("on\n"));
        assert!(parse_throttle("garbage"));
        assert!(!parse_throttle("off\n"));
    }

    #[test]
    fn only_known_cursors_are_accepted() {
        assert_eq!(parse_cursor("cross"), Some("cross"));
        assert_eq!(parse_cursor("corners\n"), Some("corners"));
        assert_eq!(parse_cursor("system"), Some("system"));
        assert_eq!(parse_cursor("Cross"), None);
        assert_eq!(parse_cursor("../evil"), None);
        assert_eq!(parse_cursor(""), None);
    }

    #[test]
    fn only_known_window_commands_are_accepted() {
        assert_eq!(parse_command("drag"), Some(WindowCommand::Drag));
        assert_eq!(parse_command("minimize"), Some(WindowCommand::Minimize));
        assert_eq!(parse_command("maximize"), Some(WindowCommand::Maximize));
        assert_eq!(parse_command("close"), Some(WindowCommand::Close));
        assert_eq!(parse_command("exec x"), None);
        assert_eq!(parse_command(""), None);
    }

    #[test]
    fn discord_urls_stay_in_app() {
        assert!(is_in_app("https://discord.com/app"));
        assert!(is_in_app("https://DISCORD.com/channels/1/2"));
        assert!(is_in_app("https://canary.discord.com/app"));
        assert!(is_in_app("https://discord.com:443/app?x=1#y"));
        assert!(is_in_app("https://discordapp.com/x"));
    }

    #[test]
    fn other_urls_leave_the_app() {
        assert!(!is_in_app("https://example.com/"));
        assert!(!is_in_app("https://notdiscord.com/"));
        assert!(!is_in_app("https://discord.com.evil.net/"));
        assert!(!is_in_app("https://evil.com/discord.com"));
        assert!(!is_in_app("https://evil.com?discord.com"));
        assert!(!is_in_app("https://user@evil.com/@discord.com"));
        assert!(!is_in_app("about:blank"));
    }

    #[test]
    fn host_parsing() {
        assert_eq!(http_host("https://a.b:8080/c?d#e"), Some("a.b"));
        assert_eq!(http_host("http://u:p@host/"), Some("host"));
        assert_eq!(http_host("mailto:x@y"), None);
    }

    #[test]
    fn pane_messages_round_trip() {
        assert_eq!(super::split_pane_message("pane0|drag"), Some((0, "drag")));
        assert_eq!(super::split_pane_message("pane1|theme:rose"), Some((1, "theme:rose")));
        assert_eq!(super::split_pane_message("pane1|a|b"), Some((1, "a|b")));
        assert_eq!(super::split_pane_message("internal:update-ready"), None);
        assert_eq!(super::split_pane_message("paneX|drag"), None);
        assert_eq!(super::split_pane_message("drag"), None);
    }

    #[test]
    fn split_panes_share_the_window_with_a_gap() {
        let width_of = |r: &wry::Rect| match r.size.to_physical::<u32>(1.0) {
            wry::dpi::PhysicalSize { width, .. } => width,
        };
        let x_of = |r: &wry::Rect| match r.position.to_physical::<i32>(1.0) {
            wry::dpi::PhysicalPosition { x, .. } => x,
        };

        let one = super::pane_bounds(1281, 800, 1);
        assert_eq!(one.len(), 1);
        assert_eq!((x_of(&one[0]), width_of(&one[0])), (0, 1281));

        let two = super::pane_bounds(1281, 800, 2);
        assert_eq!(two.len(), 2);
        let (left, right) = (&two[0], &two[1]);
        assert_eq!(x_of(left), 0);
        assert_eq!(x_of(right), width_of(left) as i32 + super::SPLIT_GAP as i32);
        // Nothing is lost: both panes and the gap cover the whole width.
        assert_eq!(width_of(left) + super::SPLIT_GAP + width_of(right), 1281);
        // The two halves differ by at most one pixel.
        assert!(width_of(left).abs_diff(width_of(right)) <= 1);
    }

    #[test]
    fn only_web_urls_are_forwarded() {
        assert!(is_web_url("https://a"));
        assert!(is_web_url("http://a"));
        assert!(!is_web_url("file:///C:/x"));
        assert!(!is_web_url("-new-window"));
    }
}
