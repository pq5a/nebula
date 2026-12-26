//! Which URLs stay inside Nebula and which open in the default browser.

use std::process::Command;

use crate::{pane, setup};

const IN_APP_HOSTS: [&str; 2] = ["discord.com", "discordapp.com"];

fn http_host(url: &str) -> Option<&str> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let host_and_port = authority.rsplit('@').next()?;
    host_and_port.split(':').next()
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
        eprintln!("could not open the browser: {e}");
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
    fn host_parsing() {
        assert_eq!(http_host("https://a.b:8080/c?d#e"), Some("a.b"));
        assert_eq!(http_host("http://u:p@host/"), Some("host"));
        assert_eq!(http_host("mailto:x@y"), None);
    }

    #[test]
    fn only_web_urls_are_forwarded() {
        assert!(is_web_url("https://a"));
        assert!(is_web_url("http://a"));
        assert!(!is_web_url("file:///C:/x"));
        assert!(!is_web_url("-new-window"));
    }
}
