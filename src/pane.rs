//! Building the web views that fill the window, and placing them.

use std::path::Path;

use serde_json::{json, Value};
use tao::{event_loop::EventLoopProxy, window::Window};
use wry::{
    dpi::{PhysicalPosition, PhysicalSize},
    PageLoadEvent, Rect, WebContext, WebView, WebViewBuilder, RGBA,
};
#[cfg(target_os = "windows")]
use wry::{MemoryUsageLevel, WebViewBuilderExtWindows, WebViewExtWindows};

use crate::{
    accounts::Secret,
    app::AppEvent,
    background, badge,
    dock::{self, Side},
    flavor, fonts,
    links::{self, NewWindow, Sender},
    prefs, region, setup, vencord, vencord_data,
};

const CHROME_SCRIPT: &str = include_str!("chrome.js");
const NOTIFICATIONS_SCRIPT: &str = include_str!("notifications.js");
const STREAMS_SCRIPT: &str = include_str!("streams.js");
const CHROME_STYLE: &str = include_str!("chrome.css");
const FORM_HTML: &str = include_str!("form.html");
const LOCK_HTML: &str = include_str!("lock.html");
const OFFLINE_HTML: &str = include_str!("offline.html");
pub const DISCORD_URL: &str = "https://discord.com/app";
pub const LOGIN_URL: &str = "https://discord.com/login";
const SPLIT_GAP: u32 = 2;

/// Changing these breaks updating. The new version starts while the old one's browser is still
/// open on the same profile, and WebView2 then never finishes opening one with other arguments.
#[cfg(target_os = "windows")]
const WEBVIEW_ARGS: &str =
    "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,MediaRouter,OptimizationHints \
    --disable-background-networking --disable-component-update --disable-sync \
    --disable-breakpad --metrics-recording-only --no-first-run --disable-default-apps";

/// Web views that share a profile must all be built with the same arguments.
pub fn with_browser_args(builder: WebViewBuilder) -> WebViewBuilder {
    #[cfg(target_os = "windows")]
    let builder = builder.with_additional_browser_args(WEBVIEW_ARGS);
    builder
}

/// Low lets the browser hand back memory it can load again. Pages keep running as normal.
pub fn set_low_memory(view: &WebView, is_low: bool) {
    #[cfg(target_os = "windows")]
    {
        let level = if is_low {
            MemoryUsageLevel::Low
        } else {
            MemoryUsageLevel::Normal
        };
        // Older WebView2 versions do not have this.
        let _ = view.set_memory_usage_level(level);
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (view, is_low);
}

/// The process that owns the windows this view's pages pop out.
pub fn browser_process(view: &WebView) -> Option<u32> {
    #[cfg(target_os = "windows")]
    {
        let mut process = 0;
        // SAFETY: called on the thread the view was made on, with a pointer that outlives the call.
        unsafe {
            let browser = view.controller().CoreWebView2().ok()?;
            browser.BrowserProcessId(&mut process).ok()?;
        }
        Some(process)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = view;
        None
    }
}

/// The page shown while Discord cannot be reached. The browser's own has no window controls.
pub fn offline_page(background: RGBA, is_split: bool, edges: &Value) -> String {
    let (red, green, blue, _) = background;
    let config = json!({ "background": [red, green, blue], "isSplit": is_split, "edges": edges });
    html_with_startup(OFFLINE_HTML, &format!("window.__nebulaOffline = {config};"))
}

/// Splits the `width` pixels that start at `left`.
fn pane_rects(left: u32, width: u32, height: u32, count: usize) -> Vec<Rect> {
    let rect = |x: u32, pane_width: u32| Rect {
        position: PhysicalPosition::new((left + x) as i32, 0).into(),
        size: PhysicalSize::new(pane_width, height).into(),
    };
    if count < 2 {
        return vec![rect(0, width)];
    }
    let left_width = width.saturating_sub(SPLIT_GAP) / 2;
    let right_x = left_width + SPLIT_GAP;
    vec![
        rect(0, left_width),
        rect(right_x, width.saturating_sub(right_x)),
    ]
}

fn dock_width(window: &Window) -> u32 {
    let width = (dock::WIDTH * window.scale_factor()).round() as u32;
    width.min(window.inner_size().width)
}

pub fn dock_rect(window: &Window, side: Side) -> Rect {
    let size = window.inner_size();
    let width = dock_width(window);
    let x = match side {
        Side::Left => 0,
        Side::Right => size.width - width,
    };
    Rect {
        position: PhysicalPosition::new(x as i32, 0).into(),
        size: PhysicalSize::new(width, size.height).into(),
    }
}

/// Where each of `count` panes goes, leaving room for the dock if it is open.
pub fn rects(window: &Window, dock: Option<Side>, count: usize) -> Vec<Rect> {
    let size = window.inner_size();
    let reserved = dock.map_or(0, |_| dock_width(window));
    let left = if dock == Some(Side::Left) {
        reserved
    } else {
        0
    };
    pane_rects(
        left,
        size.width.saturating_sub(reserved),
        size.height,
        count,
    )
}

/// Whether pane number `pane` of `count` reaches the left and the right edge of the window.
pub fn window_edges(pane: usize, count: usize, dock: Option<Side>) -> (bool, bool) {
    (
        pane == 0 && dock != Some(Side::Left),
        pane + 1 == count && dock != Some(Side::Right),
    )
}

/// Puts `script` at the top of a built-in page. WebView2 runs initialization scripts only
/// after such a page's own scripts, which is too late for values they read while starting.
pub fn html_with_startup(html: &str, script: &str) -> String {
    // The values are JSON strings, where this escape means the same character.
    let script = script.replace('<', "\\u003c");
    html.replacen("<head>", &format!("<head>\n<script>{script}</script>"), 1)
}

/// A call of one of the page's `window.__nebula*` functions, if the page has it. `argument` is
/// JavaScript, such as JSON.
pub fn page_call(function: &str, argument: &str) -> String {
    format!("window.{function} && window.{function}({argument});")
}

/// The scripts a Discord pane runs before the page loads. `profile_dir` holds its browser profile.
pub fn page_scripts(data_dir: &Path, profile_dir: &Path, dock_on: bool) -> Vec<String> {
    let mut scripts = vec![
        format!(
            "if (window.top === window) {{ window.__nebulaPrefs = {}; window.__nebulaStyle = {}; }}",
            prefs::page_settings(data_dir, dock_on),
            Value::from(CHROME_STYLE),
        ),
        STREAMS_SCRIPT.to_owned(),
        NOTIFICATIONS_SCRIPT.to_owned(),
    ];
    // Added before the main script so it can listen for `nebula:ready`.
    scripts.extend(flavor::extra_script());
    scripts.push(CHROME_SCRIPT.to_owned());
    if prefs::vencord(data_dir) {
        match vencord::script(data_dir) {
            Ok(script) => {
                scripts.push(vencord_data::script(profile_dir));
                scripts.push(script);
            }
            Err(e) => eprintln!("Vencord disabled: {e}"),
        }
    }
    scripts
}

/// Which Discord client to open, and where it starts.
pub struct Client<'a> {
    /// Names this view in every event, so ones from a view that is gone can be told apart.
    pub view: u64,
    /// Whether it is the second client, which has a button to close itself.
    pub is_split: bool,
    pub url: &'a str,
}

pub fn build_discord(
    window: &Window,
    context: &mut WebContext,
    scripts: &[String],
    background: RGBA,
    client: Client,
    proxy: EventLoopProxy<AppEvent>,
    bounds: Rect,
) -> wry::Result<WebView> {
    let view = client.view;
    let ipc_proxy = proxy.clone();
    let load_proxy = proxy.clone();
    let title_proxy = proxy.clone();
    let mut builder = WebViewBuilder::with_web_context(context)
        .with_url(client.url)
        .with_bounds(bounds)
        .with_background_color(background)
        .with_devtools(flavor::HAS_DEVTOOLS)
        .with_navigation_handler(|url| {
            let stays = links::stays_in_pane(&url);
            if !stays {
                links::open_in_browser(&url);
            }
            stays
        })
        .with_new_window_req_handler(move |url| match links::new_window(&url) {
            NewWindow::Popup => true,
            NewWindow::Pane => {
                let _ = proxy.send_event(AppEvent::OpenInPane { view, url });
                false
            }
            NewWindow::Browser => {
                links::open_in_browser(&url);
                false
            }
        })
        .with_on_page_load_handler(move |event, url| {
            let _ = match event {
                PageLoadEvent::Started => load_proxy.send_event(AppEvent::PageStarted { view }),
                PageLoadEvent::Failed => load_proxy.send_event(AppEvent::PageFailed { view, url }),
                PageLoadEvent::Finished => return,
            };
        })
        .with_document_title_changed_handler(move |title| {
            let count = badge::parse_unread(&title);
            let _ = title_proxy.send_event(AppEvent::Unread { view, count });
        })
        .with_ipc_handler(move |request| {
            if let Some(sender) = links::sender(&request.uri().to_string()) {
                let body = request.into_body();
                let _ = ipc_proxy.send_event(AppEvent::Page { view, sender, body });
            }
        });

    builder = with_browser_args(builder);
    if client.is_split {
        builder = builder.with_initialization_script("window.__nebulaIsSplit = true;");
    }
    for script in scripts {
        builder = builder.with_initialization_script(script);
    }
    builder.build_as_child(window)
}

/// The lock screen. It is a page of its own, so nothing in Discord's page can reach it.
/// `cover` names it in every event.
pub fn build_lock(
    window: &Window,
    context: &mut WebContext,
    cover: u64,
    config: &Value,
    background: RGBA,
    proxy: EventLoopProxy<AppEvent>,
    bounds: Rect,
) -> wry::Result<WebView> {
    let builder = WebViewBuilder::with_web_context(context)
        .with_html(html_with_startup(
            LOCK_HTML,
            &format!("window.__nebulaLock = {config};"),
        ))
        .with_bounds(bounds)
        .with_background_color(background)
        .with_devtools(flavor::HAS_DEVTOOLS)
        // F5 would start the page over, which no longer knows what it was asked for.
        .with_browser_accelerator_keys(false)
        // A link or file dropped on the page must not replace it.
        .with_navigation_handler(|url| links::is_built_in(&url))
        .with_new_window_req_handler(|_| false)
        .with_ipc_handler(move |request| {
            let body = request.into_body();
            let _ = proxy.send_event(AppEvent::Cover { cover, body });
        });
    with_browser_args(builder).build_as_child(window)
}

/// Nebula's own page for passwords and questions. Like the lock screen, nothing in Discord's page
/// can reach it. `form` names it in every event.
pub fn build_form(
    window: &Window,
    context: &mut WebContext,
    form: u64,
    config: &Value,
    background: RGBA,
    proxy: EventLoopProxy<AppEvent>,
    bounds: Rect,
) -> wry::Result<WebView> {
    let builder = WebViewBuilder::with_web_context(context)
        .with_html(html_with_startup(
            FORM_HTML,
            &format!("window.__nebulaForm = {config};"),
        ))
        .with_bounds(bounds)
        .with_background_color(background)
        .with_devtools(flavor::HAS_DEVTOOLS)
        // A link or file dropped on the page must not replace it.
        .with_navigation_handler(|url| links::is_built_in(&url))
        .with_new_window_req_handler(|_| false)
        .with_ipc_handler(move |request| {
            let body = Secret::new(request.into_body());
            let _ = proxy.send_event(AppEvent::Form { form, body });
        });
    // Reloading would lose what was typed, and the page with it.
    #[cfg(target_os = "windows")]
    let builder = builder.with_browser_accelerator_keys(false);
    with_browser_args(builder).build_as_child(window)
}

/// The setup page, prefilled with whatever was chosen before.
pub fn build_setup(
    window: &Window,
    context: &mut WebContext,
    view: u64,
    data_dir: &Path,
    background: RGBA,
    proxy: EventLoopProxy<AppEvent>,
    bounds: Rect,
) -> wry::Result<WebView> {
    let (location, custom_dir) = setup::current_location(data_dir);
    let (desktop, start_menu) = setup::current_shortcuts(data_dir);
    let current = json!({
        "location": location,
        "customDir": custom_dir,
        "isInstalled": setup::is_installed(data_dir),
        "desktopShortcut": desktop,
        "startMenu": start_menu,
        "prefs": prefs::setup_settings(data_dir, dock::saved(data_dir)),
        "hasBackground": background::exists(data_dir),
        "vencord": prefs::vencord(data_dir),
        "fonts": fonts::installed(),
        "region": region::json(),
    });
    let builder = WebViewBuilder::with_web_context(context)
        .with_html(html_with_startup(
            setup::HTML,
            &format!("window.__nebulaSetup = {current};"),
        ))
        .with_bounds(bounds)
        .with_background_color(background)
        .with_devtools(flavor::HAS_DEVTOOLS)
        // A link or file dropped on the page must not replace it.
        .with_navigation_handler(|url| links::is_built_in(&url))
        .with_new_window_req_handler(|url| {
            links::open_in_browser(&url);
            false
        })
        .with_ipc_handler(move |request| {
            let sender = Sender::BuiltIn;
            let body = request.into_body();
            let _ = proxy.send_event(AppEvent::Page { view, sender, body });
        });
    with_browser_args(builder).build_as_child(window)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(rect: &Rect) -> (i32, u32) {
        (
            rect.position.to_physical::<i32>(1.0).x,
            rect.size.to_physical::<u32>(1.0).width,
        )
    }

    #[test]
    fn startup_values_cannot_close_their_script() {
        let page = html_with_startup("<html><head></head></html>", r#"x = "</script>";"#);
        assert_eq!(
            page,
            "<html><head>\n<script>x = \"\\u003c/script>\";</script></head></html>"
        );
    }

    #[test]
    fn the_offline_page_gets_its_colours() {
        let page = offline_page((13, 10, 31, 255), true, &json!({ "left": false }));
        assert!(page.contains(
            r#"window.__nebulaOffline = {"background":[13,10,31],"edges":{"left":false},"isSplit":true};</script>"#
        ));
    }

    #[test]
    fn only_outer_panes_reach_the_window_edges() {
        let (left, right) = (Some(Side::Left), Some(Side::Right));
        assert_eq!(window_edges(0, 1, None), (true, true));
        assert_eq!(window_edges(0, 1, right), (true, false));
        assert_eq!(window_edges(0, 1, left), (false, true));
        assert_eq!(window_edges(0, 2, None), (true, false));
        assert_eq!(window_edges(1, 2, None), (false, true));
        assert_eq!(window_edges(1, 2, right), (false, false));
        assert_eq!(window_edges(0, 2, left), (false, false));
        assert_eq!(window_edges(1, 2, left), (false, true));
    }

    #[test]
    fn panes_start_after_a_dock_on_the_left() {
        assert_eq!(span(&pane_rects(320, 960, 800, 1)[0]), (320, 960));
        let two = pane_rects(320, 960, 800, 2);
        assert_eq!(span(&two[0]).0, 320);
        let (x, width) = span(&two[1]);
        assert_eq!(x as u32 + width, 1280);
    }

    #[test]
    fn split_panes_share_the_window_with_a_gap() {
        let one = pane_rects(0, 1281, 800, 1);
        assert_eq!(one.len(), 1);
        assert_eq!(span(&one[0]), (0, 1281));

        let two = pane_rects(0, 1281, 800, 2);
        assert_eq!(two.len(), 2);
        let (left_x, left_width) = span(&two[0]);
        let (right_x, right_width) = span(&two[1]);
        assert_eq!(left_x, 0);
        assert_eq!(right_x, (left_width + SPLIT_GAP) as i32);
        assert_eq!(left_width + SPLIT_GAP + right_width, 1281);
        assert!(left_width.abs_diff(right_width) <= 1);
    }

    #[test]
    fn a_window_narrower_than_the_gap_does_not_underflow() {
        for width in 0..=SPLIT_GAP + 1 {
            let two = pane_rects(0, width, 0, 2);
            assert_eq!(
                span(&two[0]).1 + span(&two[1]).1,
                width.saturating_sub(SPLIT_GAP)
            );
        }
        assert_eq!(pane_rects(0, 800, 600, 0).len(), 1);
    }
}
