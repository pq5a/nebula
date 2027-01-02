//! The text messages the in-page scripts send to Nebula.

use tao::window::ResizeDirection;

use crate::{accounts, dock, links::Sender, lock, prefs};

#[derive(Debug, PartialEq)]
pub enum WindowCommand {
    Drag,
    Minimize,
    Maximize,
    Close,
    /// Starts resizing at an edge or corner. The panes cover the window's own edges.
    Resize(ResizeDirection),
}

#[derive(Debug, PartialEq)]
pub enum PageMessage<'a> {
    Window(WindowCommand),
    AppReady,
    /// The pane got the keyboard.
    Focus,
    /// The page shown without a connection found one.
    Retry,
    Split,
    Unsplit,
    /// Another Nebula window beside this one.
    NewWindow,
    UpdateAnswer(bool),
    Theme(&'a str),
    CustomTheme(&'a str),
    Palette(&'a str),
    Glass(bool),
    /// Blur, opacity, colour and shine.
    GlassLook([u32; 4]),
    WallSides(bool),
    Throttle(bool),
    Performance(bool),
    /// Percent.
    Zoom(u32),
    OnTop(bool),
    CloseToTray(bool),
    /// Whether Nebula opens when Windows starts.
    Startup(bool),
    Badge(bool),
    /// Something on the page, such as a video, went full screen or came back.
    PageFullscreen(bool),
    /// Video is being sent or received, or no longer is.
    Streaming(bool),
    /// Discord opened a connection for a call, or closed the last one.
    Call(bool),
    /// F11.
    ToggleFullscreen,
    ClockHours(&'static str),
    TempUnit(&'static str),
    UpdateCheck,
    Cursor(&'a str),
    /// One of Nebula's fonts, or `own:` and the name of one on this PC.
    Font(&'a str),
    /// Asks for the names of the fonts on this PC.
    FontList,
    /// The user's own pointer, as it is saved. Empty removes it.
    CursorPicture(&'a str),
    HomeColor(&'a str),
    HomeLogo(bool),
    /// The user's own picture for the home button. Empty goes back to the logo.
    HomePicture(&'a str),
    Dock(bool),
    DockSide(dock::Side),
    /// The dock cards that are switched off, like `time,weather`.
    HiddenWidgets(&'a str),
    BackgroundGet,
    /// A picture as a data URL.
    BackgroundSet(&'a str),
    BackgroundClear,
    BackgroundBlur(&'a str),
    LookupResult(&'a str),
    Profile(&'a str),
    Account(accounts::Request),
    PlaceSearch(&'a str),
    /// A place as JSON, or `auto`.
    WeatherPlace(&'a str),
    ClockPlace(&'a str),
    /// Nebula asks for the password itself, in a page of its own. The same goes for `Import`.
    Export,
    Import,
    /// A copy of everything Vencord saved, as JSON.
    VencordData(&'a str),
    /// Asks for the newest of those copies.
    VencordCopy,
    /// Lock Nebula, or choose a PIN if there is none.
    Lock,
    /// Open the lock screen to choose, change or remove the PIN.
    LockSetup(lock::Mode),
    /// These two only open Nebula's own question.
    WipeAll,
    SetupRestart,
    SetupFinish(&'a str),
    SetupClose,
}

pub fn parse_edge(text: &str) -> Option<ResizeDirection> {
    Some(match text {
        "n" => ResizeDirection::North,
        "ne" => ResizeDirection::NorthEast,
        "e" => ResizeDirection::East,
        "se" => ResizeDirection::SouthEast,
        "s" => ResizeDirection::South,
        "sw" => ResizeDirection::SouthWest,
        "w" => ResizeDirection::West,
        "nw" => ResizeDirection::NorthWest,
        _ => return None,
    })
}

fn switch(value: &str) -> Option<bool> {
    match value {
        "on" => Some(true),
        "off" => Some(false),
        _ => None,
    }
}

impl<'a> PageMessage<'a> {
    pub fn parse(text: &'a str) -> Option<Self> {
        if text.starts_with('{') {
            return accounts::parse_request(text).map(Self::Account);
        }
        let message = match text {
            "drag" => Self::Window(WindowCommand::Drag),
            "minimize" => Self::Window(WindowCommand::Minimize),
            "maximize" => Self::Window(WindowCommand::Maximize),
            "close" => Self::Window(WindowCommand::Close),
            "app:ready" => Self::AppReady,
            "focus" => Self::Focus,
            "offline:retry" => Self::Retry,
            "split" => Self::Split,
            "window:new" => Self::NewWindow,
            "unsplit" => Self::Unsplit,
            "fullscreen:toggle" => Self::ToggleFullscreen,
            "update:check" => Self::UpdateCheck,
            "update:yes" => Self::UpdateAnswer(true),
            "update:no" => Self::UpdateAnswer(false),
            "background-get" => Self::BackgroundGet,
            "background-clear" => Self::BackgroundClear,
            "font-list" => Self::FontList,
            "export" => Self::Export,
            "import" => Self::Import,
            "vencord-copy" => Self::VencordCopy,
            "lock" => Self::Lock,
            "lock:set" => Self::LockSetup(lock::Mode::Set),
            "lock:change" => Self::LockSetup(lock::Mode::Change),
            "lock:remove" => Self::LockSetup(lock::Mode::Remove),
            "wipe:all" => Self::WipeAll,
            "setup:restart" => Self::SetupRestart,
            "setup:close" => Self::SetupClose,
            _ => {
                if let Some(json) = text.strip_prefix("setup:finish:") {
                    return Some(Self::SetupFinish(json));
                }
                let (kind, value) = text.split_once(':')?;
                match kind {
                    "resize" => Self::Window(WindowCommand::Resize(parse_edge(value)?)),
                    "theme" => Self::Theme(value),
                    "custom" => Self::CustomTheme(value),
                    "palette" => Self::Palette(value),
                    "glass" => Self::Glass(switch(value)?),
                    "glass-look" => Self::GlassLook(prefs::parse_glass_look(value)?),
                    "wall-sides" => Self::WallSides(switch(value)?),
                    "throttle" => Self::Throttle(switch(value)?),
                    "performance" => Self::Performance(switch(value)?),
                    "zoom" => Self::Zoom(prefs::parse_zoom(value)?),
                    "on-top" => Self::OnTop(switch(value)?),
                    "close-to-tray" => Self::CloseToTray(switch(value)?),
                    "startup" => Self::Startup(switch(value)?),
                    "badge" => Self::Badge(switch(value)?),
                    "fullscreen" => Self::PageFullscreen(switch(value)?),
                    "streaming" => Self::Streaming(switch(value)?),
                    "call" => Self::Call(switch(value)?),
                    "clock-hours" => Self::ClockHours(prefs::known_clock_hours(value)?),
                    "temp-unit" => Self::TempUnit(prefs::known_temp_unit(value)?),
                    "cursor" => Self::Cursor(value),
                    "cursor-picture" if value.is_empty() || prefs::is_cursor_picture(value) => {
                        Self::CursorPicture(value)
                    }
                    "font" if prefs::is_font(value) => Self::Font(value),
                    "home" => Self::HomeColor(value),
                    "home-logo" => Self::HomeLogo(switch(value)?),
                    "home-picture" if value.is_empty() || prefs::is_home_picture(value) => {
                        Self::HomePicture(value)
                    }
                    "dock" => Self::Dock(switch(value)?),
                    "dock-side" => Self::DockSide(dock::Side::parse(value)?),
                    "hidden-widgets" => Self::HiddenWidgets(value),
                    "background-set" => Self::BackgroundSet(value),
                    "background-blur" => Self::BackgroundBlur(value),
                    "lookup-result" => Self::LookupResult(value),
                    "place-search" => Self::PlaceSearch(value),
                    "weather-place" => Self::WeatherPlace(value),
                    "clock-place" => Self::ClockPlace(value),
                    "profile" => Self::Profile(value),
                    "vencord-data" => Self::VencordData(value),
                    _ => return None,
                }
            }
        };
        Some(message)
    }

    /// Whether Discord's page may still send this while Nebula is locked, or while one of Nebula's
    /// own questions covers it. That is only what it reports by itself, never what someone has to
    /// click, and nothing that is answered with saved data.
    pub fn works_while_locked(&self) -> bool {
        matches!(
            self,
            Self::AppReady
                | Self::Palette(_)
                | Self::BackgroundGet
                | Self::PageFullscreen(false)
                | Self::Streaming(_)
                | Self::Call(_)
                | Self::Profile(_)
                | Self::LookupResult(_)
                | Self::VencordData(_)
                | Self::VencordCopy
                | Self::Account(accounts::Request::LoginPage)
        )
    }

    /// Only pages of `https://discord.com` may change settings. That is every script on them, as a
    /// script can also change the path it seems to run at. So Nebula asks the user itself, in its
    /// own page, before anything that touches accounts, passwords or everything that is saved.
    pub fn is_allowed_from(&self, sender: Sender) -> bool {
        match sender {
            Sender::Discord => {
                !matches!(self, Self::Retry | Self::SetupFinish(_) | Self::SetupClose)
            }
            Sender::OtherPage => matches!(self, Self::Window(_)),
            Sender::BuiltIn => matches!(
                self,
                Self::Window(_)
                    | Self::Focus
                    | Self::Retry
                    | Self::Unsplit
                    | Self::ToggleFullscreen
                    | Self::PlaceSearch(_)
                    | Self::SetupFinish(_)
                    | Self::SetupClose
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_commands_are_recognised() {
        assert_eq!(
            PageMessage::parse("drag"),
            Some(PageMessage::Window(WindowCommand::Drag))
        );
        assert_eq!(
            PageMessage::parse("close"),
            Some(PageMessage::Window(WindowCommand::Close))
        );
        assert_eq!(PageMessage::parse("exec x"), None);
        assert_eq!(PageMessage::parse(""), None);
    }

    #[test]
    fn only_discord_may_send_everything() {
        let allowed = |text: &str| {
            let message = PageMessage::parse(text).unwrap();
            [Sender::Discord, Sender::OtherPage, Sender::BuiltIn]
                .map(|sender| message.is_allowed_from(sender))
        };
        assert_eq!(allowed("close"), [true, true, true]);
        assert_eq!(allowed("resize:n"), [true, true, true]);
        assert_eq!(allowed("offline:retry"), [false, false, true]);
        assert_eq!(allowed("setup:close"), [false, false, true]);
        assert_eq!(allowed("setup:finish:{}"), [false, false, true]);
        assert_eq!(allowed("place-search:{}"), [true, false, true]);
        for text in [
            "wipe:all",
            "window:new",
            "import",
            "vencord-data:{}",
            "vencord-copy",
            r#"{"op":"list"}"#,
        ] {
            assert_eq!(allowed(text), [true, false, false], "{text}");
        }
    }

    #[test]
    fn every_edge_can_be_dragged() {
        for edge in ["n", "ne", "e", "se", "s", "sw", "w", "nw"] {
            let message = format!("resize:{edge}");
            assert!(
                matches!(
                    PageMessage::parse(&message),
                    Some(PageMessage::Window(WindowCommand::Resize(_)))
                ),
                "{edge}"
            );
        }
        assert_eq!(parse_edge("sw"), Some(ResizeDirection::SouthWest));
        assert_eq!(PageMessage::parse("resize:x"), None);
        assert_eq!(PageMessage::parse("resize:"), None);
    }

    #[test]
    fn values_keep_their_own_colons() {
        assert_eq!(
            PageMessage::parse(r#"custom:{"bg":"x"}"#),
            Some(PageMessage::CustomTheme(r#"{"bg":"x"}"#))
        );
        assert_eq!(
            PageMessage::parse("setup:finish:{}"),
            Some(PageMessage::SetupFinish("{}"))
        );
    }

    #[test]
    fn switches_only_accept_on_and_off() {
        assert_eq!(PageMessage::parse("dock:on"), Some(PageMessage::Dock(true)));
        assert_eq!(
            PageMessage::parse("glass:off"),
            Some(PageMessage::Glass(false))
        );
        assert_eq!(PageMessage::parse("throttle:maybe"), None);
        assert_eq!(
            PageMessage::parse("streaming:on"),
            Some(PageMessage::Streaming(true))
        );
        assert_eq!(
            PageMessage::parse("call:off"),
            Some(PageMessage::Call(false))
        );
        assert_eq!(PageMessage::parse("call:yes"), None);
        assert_eq!(
            PageMessage::parse("performance:on"),
            Some(PageMessage::Performance(true))
        );
    }

    #[test]
    fn window_settings_are_checked() {
        for (text, message) in [
            ("zoom:125", PageMessage::Zoom(125)),
            (
                "glass-look:24,50,100,0",
                PageMessage::GlassLook([24, 50, 100, 0]),
            ),
            ("on-top:on", PageMessage::OnTop(true)),
            ("close-to-tray:off", PageMessage::CloseToTray(false)),
            ("startup:on", PageMessage::Startup(true)),
            ("badge:off", PageMessage::Badge(false)),
            ("fullscreen:on", PageMessage::PageFullscreen(true)),
            ("fullscreen:toggle", PageMessage::ToggleFullscreen),
            ("clock-hours:24", PageMessage::ClockHours("24")),
            ("temp-unit:f", PageMessage::TempUnit("f")),
            ("font:mono", PageMessage::Font("mono")),
            ("font:own:Papyrus", PageMessage::Font("own:Papyrus")),
            ("font-list", PageMessage::FontList),
            ("dock-side:left", PageMessage::DockSide(dock::Side::Left)),
            ("update:check", PageMessage::UpdateCheck),
        ] {
            assert_eq!(PageMessage::parse(text), Some(message), "{text}");
        }
        for text in [
            "zoom:20",
            "glass-look:24,50",
            "glass-look:99,50,100,100",
            "zoom:x",
            "on-top:yes",
            "clock-hours:13",
            "temp-unit:k",
            "font:papyrus",
            "font:own:",
            "dock-side:top",
            "fullscreen:",
        ] {
            assert_eq!(PageMessage::parse(text), None, "{text}");
        }
    }

    #[test]
    fn every_widget_can_be_shown_again() {
        assert_eq!(
            PageMessage::parse("hidden-widgets:"),
            Some(PageMessage::HiddenWidgets(""))
        );
        assert_eq!(
            PageMessage::parse("background-set:data:image/webp;base64,AA=="),
            Some(PageMessage::BackgroundSet("data:image/webp;base64,AA=="))
        );
    }

    #[test]
    fn an_own_cursor_is_a_picture_or_nothing() {
        let picture = "0,0;data:image/webp;base64,AA==";
        assert_eq!(
            PageMessage::parse(&format!("cursor-picture:{picture}")),
            Some(PageMessage::CursorPicture(picture))
        );
        assert_eq!(
            PageMessage::parse("cursor-picture:"),
            Some(PageMessage::CursorPicture(""))
        );
        assert_eq!(PageMessage::parse("cursor-picture:0,0;a.png"), None);
    }

    #[test]
    fn a_home_picture_is_a_picture_or_nothing() {
        let picture = "data:image/webp;base64,AA==";
        assert_eq!(
            PageMessage::parse(&format!("home-picture:{picture}")),
            Some(PageMessage::HomePicture(picture))
        );
        assert_eq!(
            PageMessage::parse("home-picture:"),
            Some(PageMessage::HomePicture(""))
        );
        assert_eq!(PageMessage::parse("home-picture:https://a.b/c.png"), None);
    }

    #[test]
    fn passwords_are_not_taken_from_the_page() {
        assert_eq!(PageMessage::parse("export"), Some(PageMessage::Export));
        assert_eq!(PageMessage::parse("import"), Some(PageMessage::Import));
        for text in ["export:", "export:pw", "import-unlock:pw", "wipe:close"] {
            assert_eq!(PageMessage::parse(text), None, "{text}");
        }
    }

    #[test]
    fn account_requests_are_json() {
        assert_eq!(
            PageMessage::parse(r#"{"op":"list"}"#),
            Some(PageMessage::Account(accounts::Request::List {
                email: String::new()
            }))
        );
    }

    #[test]
    fn malformed_window_messages_are_refused() {
        for text in [
            "zoom:",
            "zoom:49",
            "zoom:201",
            "zoom:-100",
            "zoom:125%",
            "zoom:99999999999999999999",
            "resize:N",
            "resize:ne ",
            "resize:n:s",
            "fullscreen:ON",
            "fullscreen:toggle ",
            "startup:",
            "badge:true",
            "update:check:now",
            "Focus",
            "{",
            r#"{"op":1}"#,
        ] {
            assert_eq!(PageMessage::parse(text), None, "{text}");
        }
        assert_eq!(PageMessage::parse("zoom:50"), Some(PageMessage::Zoom(50)));
        assert_eq!(PageMessage::parse("zoom:200"), Some(PageMessage::Zoom(200)));
    }

    #[test]
    fn a_locked_page_can_only_report() {
        let works = |text: &str| PageMessage::parse(text).unwrap().works_while_locked();
        for text in [
            "app:ready",
            "call:on",
            "streaming:off",
            r#"{"op":"login-page"}"#,
        ] {
            assert!(works(text), "{text}");
        }
        for text in [
            "lock",
            "lock:remove",
            "split",
            "window:new",
            "export",
            "import",
            r#"{"op":"list"}"#,
            r#"{"op":"add"}"#,
            "theme:rose",
            "dock:off",
            "fullscreen:on",
            "wipe:all",
            "setup:restart",
            "update:yes",
            r#"{"op":"switch","id":"a"}"#,
            r#"{"op":"remove","id":"a"}"#,
        ] {
            assert!(!works(text), "{text}");
        }
    }

    #[test]
    fn settings_of_this_pc_are_only_taken_from_discord() {
        let allowed = |text: &str| {
            let message = PageMessage::parse(text).unwrap();
            [Sender::Discord, Sender::OtherPage, Sender::BuiltIn]
                .map(|sender| message.is_allowed_from(sender))
        };
        for text in [
            "zoom:100",
            "on-top:on",
            "close-to-tray:on",
            "startup:on",
            "badge:off",
            "fullscreen:on",
            "clock-hours:12",
            "temp-unit:c",
            "update:check",
            "update:yes",
        ] {
            assert_eq!(allowed(text), [true, false, false], "{text}");
        }
        assert_eq!(allowed("fullscreen:toggle"), [true, false, true]);
        assert_eq!(allowed("focus"), [true, false, true]);
    }
}
