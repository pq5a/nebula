//! Which URLs stay inside Nebula and which open in the default browser.

use std::{process::Command, thread};

use crate::{pane, setup, updater};

const IN_APP_HOSTS: [&str; 2] = ["discord.com", "discordapp.com"];
/// Where Discord's calls and streams open when they are popped out.
const POPOUT_PATH: &str = "/popout";
/// Pages of Discord's client. Any other page of the site is an article or a form.
const CLIENT_PAGES: [&str; 5] = ["app", "channels", "login", "register", "invite"];
/// Pages the client opens to finish a step, such as allowing an app. They need its login, and
/// answer the page that opened them.
const STEP_PAGES: [&str; 3] = ["oauth2", "billing", "connections"];

/// Who a page message came from, which decides what it may ask for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sender {
    /// Discord's client.
    Discord,
    /// Another page a pane can show, such as a file or a different Discord site.
    OtherPage,
    /// A page Nebula made itself, such as setup.
    BuiltIn,
}

/// What to do with a page that asks for a window of its own.
#[derive(Debug, PartialEq)]
pub enum NewWindow {
    Popup,
    Pane,
    Browser,
}

/// The part of an address before its path, given what follows the scheme. Browsers read a
/// backslash as a slash.
fn authority(rest: &str) -> &str {
    rest.split(['/', '\\', '?', '#']).next().unwrap_or_default()
}

fn http_host(url: &str) -> Option<&str> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let authority = authority(rest);
    let host_and_port = authority.rsplit('@').next()?;
    host_and_port.split(':').next()
}

/// Whether the page's origin is exactly `https://discord.com`.
pub fn is_discord(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let authority = authority(rest);
    let host = authority.strip_suffix(":443").unwrap_or(authority);
    host.eq_ignore_ascii_case(IN_APP_HOSTS[0])
}

pub fn sender(url: &str) -> Option<Sender> {
    if is_discord(url) {
        Some(Sender::Discord)
    } else if is_in_app(url) {
        Some(Sender::OtherPage)
    } else if is_built_in(url) {
        Some(Sender::BuiltIn)
    } else {
        None
    }
}

fn is_file(url: &str) -> bool {
    url.get(..5)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("file:"))
}

/// Whether `url` is a page Nebula made itself. Such pages are loaded from text, so a link or a
/// file dropped on one must not replace it.
pub fn is_built_in(url: &str) -> bool {
    ["about:", "data:"].iter().any(|scheme| {
        url.get(..scheme.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(scheme))
    })
}

/// Whether a pane may go to `url`. Schemes of other programs are left to the browser.
pub fn stays_in_pane(url: &str) -> bool {
    is_in_app(url) || !(is_web_url(url) || is_file(url))
}

/// The part of an address after its host, without the query.
fn path(url: &str) -> &str {
    let url = url.split(['?', '#']).next().unwrap_or_default();
    let after_scheme = url.split_once("://").map_or("", |(_, rest)| rest);
    after_scheme
        .find('/')
        .map_or("", |start| &after_scheme[start..])
}

fn first_folder(url: &str) -> &str {
    path(url).split('/').nth(1).unwrap_or_default()
}

/// Whether Discord's client is running at `url`, possibly with a call.
pub fn is_running_client(url: &str) -> bool {
    is_discord(url) && matches!(first_folder(url), "app" | "channels")
}

/// A popup is a bare browser window without Nebula's rules, so only the few Discord needs get
/// one. Everything else, files included, opens where it can be used.
pub fn new_window(url: &str) -> NewWindow {
    // Filled in by the page that opened it, like Vencord's QuickCSS editor.
    if url == "about:blank" {
        return NewWindow::Popup;
    }
    if !is_discord(url) {
        return NewWindow::Browser;
    }
    let page = first_folder(url);
    if path(url).trim_end_matches('/') == POPOUT_PATH || STEP_PAGES.contains(&page) {
        return NewWindow::Popup;
    }
    if CLIENT_PAGES.contains(&page) {
        NewWindow::Pane
    } else {
        NewWindow::Browser
    }
}

pub fn is_in_app(url: &str) -> bool {
    http_host(url).is_some_and(|host| {
        let host = host.to_ascii_lowercase();
        IN_APP_HOSTS.iter().any(|allowed| {
            host.strip_suffix(allowed)
                .is_some_and(|subdomain| subdomain.is_empty() || subdomain.ends_with('.'))
        })
    })
}

/// Whether `url` is a picture on Discord's own servers.
pub fn is_discord_picture(url: &str) -> bool {
    url.starts_with("https://")
        && (is_in_app(url) || http_host(url) == Some("media.discordapp.net"))
}

/// Only Discord's own login page may be given a saved password.
pub fn is_login_page(url: &str) -> bool {
    url.strip_prefix(pane::LOGIN_URL)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', '?', '#']))
}

pub fn is_web_url(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

pub fn open_in_browser(url: &str) {
    if !is_web_url(url) {
        return;
    }
    #[cfg(target_os = "windows")]
    let result = Command::new(setup::system_exe("rundll32.exe"))
        .arg("url.dll,FileProtocolHandler")
        .arg(url)
        .spawn();
    #[cfg(not(target_os = "windows"))]
    let result = Command::new("xdg-open").arg(url).spawn();

    if let Err(e) = result {
        // On a thread, as this is called while a page waits for an answer.
        thread::spawn(move || {
            updater::show_error(&format!("Nebula could not open your browser: {e}"));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn steps_that_need_the_login_get_a_popup() {
        for url in [
            "about:blank",
            "https://discord.com/oauth2/authorize?client_id=1",
            "https://discord.com/billing/popup-bridge/callback",
        ] {
            assert_eq!(new_window(url), NewWindow::Popup, "{url}");
        }
        assert_eq!(
            new_window("https://discord.com.evil.net/oauth2/authorize"),
            NewWindow::Browser
        );
    }

    #[test]
    fn a_running_client_is_recognised() {
        assert!(is_running_client("https://discord.com/channels/1/2"));
        assert!(is_running_client("https://discord.com/app"));
        assert!(!is_running_client("https://discord.com/login"));
        assert!(!is_running_client("https://discord.com/channelsx"));
        assert!(!is_running_client("https://example.com/channels/1"));
        assert!(!is_running_client("about:blank"));
    }

    #[test]
    fn passwords_only_go_to_the_login_page() {
        assert!(is_login_page("https://discord.com/login"));
        assert!(is_login_page(
            "https://discord.com/login?redirect_to=%2Fapp"
        ));
        assert!(!is_login_page("https://discord.com/loginx"));
        assert!(!is_login_page("https://discord.com/app"));
        assert!(!is_login_page("http://discord.com/login"));
        assert!(!is_login_page("https://cdn.discordapp.com/login"));
        assert!(!is_login_page("https://discord.com.evil.net/login"));
        assert!(!is_login_page("about:blank"));
    }

    #[test]
    fn only_discords_own_origin_is_trusted() {
        for url in [
            "https://discord.com",
            "https://discord.com/app",
            "https://DISCORD.com:443/app",
            "https://discord.com?x",
        ] {
            assert_eq!(sender(url), Some(Sender::Discord), "{url}");
        }
        for url in [
            "http://discord.com/app",
            "https://discord.com:8443/app",
            "https://ptb.discord.com/app",
            "https://cdn.discordapp.com/x.html",
            "https://user@discord.com/app",
        ] {
            assert_eq!(sender(url), Some(Sender::OtherPage), "{url}");
        }
        assert_eq!(sender("https://discord.com.evil.net/app"), None);
        assert_eq!(sender("https://discord.com@evil.net/app"), None);
        assert_eq!(sender("file:///C:/x.html"), None);
        assert_eq!(sender("about:blank"), Some(Sender::BuiltIn));
    }

    #[test]
    fn only_the_call_popout_gets_a_window() {
        for url in [
            "https://discord.com/popout",
            "https://discord.com/popout/?x=1",
        ] {
            assert_eq!(new_window(url), NewWindow::Popup, "{url}");
        }
        for url in [
            "https://discord.com/channels/@me/1",
            "https://discord.com/app?x",
            "https://discord.com/invite/abc",
        ] {
            assert_eq!(new_window(url), NewWindow::Pane, "{url}");
        }
        for url in [
            "https://cdn.discordapp.com/attachments/1/2/a.pdf",
            "https://support.discord.com/hc",
            "https://discord.com",
            "https://discord.com/terms",
            "https://discord.com/popouts",
            "http://discord.com/popout",
            "https://ptb.discord.com/popout",
            "https://example.com/popout",
        ] {
            assert_eq!(new_window(url), NewWindow::Browser, "{url}");
        }
    }

    #[test]
    fn dropped_files_never_replace_a_page() {
        for url in ["file:///C:/x.html", "FILE:///C:/x.html"] {
            assert!(!stays_in_pane(url) && !is_built_in(url), "{url}");
        }
        assert!(stays_in_pane("https://discord.com/app"));
        assert!(stays_in_pane("about:blank"));
        assert!(stays_in_pane("spotify:track:1"));
        assert!(!stays_in_pane("https://example.com/"));
        assert!(!is_built_in("https://discord.com/app"));
        assert!(is_built_in("data:text/html;base64,AA=="));
        for url in ["spotify:track:1", "blob:null/1", "javascript:x"] {
            assert!(!is_built_in(url), "{url}");
            assert_eq!(sender(url), None, "{url}");
        }
    }

    #[test]
    fn pictures_come_from_discords_servers() {
        for url in [
            "https://cdn.discordapp.com/avatars/1/a.webp?size=80",
            "https://discord.com/assets/a.png",
            "https://media.discordapp.net/a.png",
        ] {
            assert!(is_discord_picture(url), "{url}");
        }
        for url in [
            "http://cdn.discordapp.com/a.png",
            "https://example.com/a.png",
            "https://media.discordapp.net.evil.com/a.png",
            "data:image/png;base64,AA==",
            "",
        ] {
            assert!(!is_discord_picture(url), "{url}");
        }
    }

    #[test]
    fn host_parsing() {
        assert_eq!(http_host("https://a.b:8080/c?d#e"), Some("a.b"));
        assert_eq!(http_host("http://u:p@host/"), Some("host"));
        assert_eq!(http_host("mailto:x@y"), None);
        assert_eq!(
            http_host(r"https://evil.com\@discord.com/"),
            Some("evil.com")
        );
        assert!(!is_in_app(r"https://evil.com\@discord.com/"));
        assert!(!is_discord(r"https://evil.com\@discord.com/"));
    }

    #[test]
    fn only_web_urls_are_forwarded() {
        assert!(is_web_url("https://a"));
        assert!(is_web_url("http://a"));
        assert!(!is_web_url("file:///C:/x"));
        assert!(!is_web_url("-new-window"));
    }

    #[test]
    fn lookalikes_of_discords_origin_are_not_trusted() {
        for url in [
            "https://discord.com./app",
            "https://discord.com:4430/app",
            "https://discord.com:443:443/app",
            "https://discord.com:@evil.net/app",
            "https://discord.com:443@evil.net/app",
            "https://evil.net/https://discord.com/app",
            "https://evil.net#@discord.com",
            "https://xn--dscord-bua.com/app",
            "https://d\u{456}scord.com/app",
            "https://discord.co/app",
            "https:/discord.com/app",
            " https://discord.com/app",
            "wss://discord.com/app",
            "blob:https://discord.com/1",
        ] {
            assert!(!is_discord(url), "{url}");
            assert_ne!(sender(url), Some(Sender::Discord), "{url}");
            assert_eq!(new_window(url), NewWindow::Browser, "{url}");
        }
    }

    #[test]
    fn a_popout_needs_the_exact_origin() {
        for url in [
            "https://discord.com:8443/popout",
            "https://user@discord.com/popout",
            "https://discord.com.evil.net/popout",
            "https://discord.com/x/popout",
            "https://discord.com/?/popout",
        ] {
            assert_eq!(new_window(url), NewWindow::Browser, "{url}");
        }
        assert_eq!(
            new_window("https://discord.com:443/popout#a"),
            NewWindow::Popup
        );
    }
}
