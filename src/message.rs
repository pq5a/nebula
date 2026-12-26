//! The text messages the in-page scripts send to Nebula.

use crate::accounts;

#[derive(Debug, PartialEq)]
pub enum WindowCommand {
    Drag,
    Minimize,
    Maximize,
    Close,
}

#[derive(Debug, PartialEq)]
pub enum PageMessage<'a> {
    Window(WindowCommand),
    AppReady,
    Split,
    Unsplit,
    UpdateAnswer(bool),
    Theme(&'a str),
    CustomTheme(&'a str),
    Palette(&'a str),
    Glass(bool),
    Throttle(bool),
    Cursor(&'a str),
    HomeColor(&'a str),
    Dock(bool),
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
    /// The password that locks the saved accounts. Empty leaves them out.
    Export(&'a str),
    Import,
    ImportUnlock(&'a str),
    ImportCancel,
    /// A copy of everything Vencord saved, as JSON.
    VencordData(&'a str),
    WipeAll,
    WipeClose,
    SetupRestart,
    SetupFinish(&'a str),
    SetupClose,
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
            "split" => Self::Split,
            "unsplit" => Self::Unsplit,
            "update:yes" => Self::UpdateAnswer(true),
            "update:no" => Self::UpdateAnswer(false),
            "background-get" => Self::BackgroundGet,
            "background-clear" => Self::BackgroundClear,
            "import" => Self::Import,
            "import-cancel" => Self::ImportCancel,
            "wipe:all" => Self::WipeAll,
            "wipe:close" => Self::WipeClose,
            "setup:restart" => Self::SetupRestart,
            "setup:close" => Self::SetupClose,
            _ => {
                if let Some(json) = text.strip_prefix("setup:finish:") {
                    return Some(Self::SetupFinish(json));
                }
                let (kind, value) = text.split_once(':')?;
                match kind {
                    "theme" => Self::Theme(value),
                    "custom" => Self::CustomTheme(value),
                    "palette" => Self::Palette(value),
                    "glass" => Self::Glass(switch(value)?),
                    "throttle" => Self::Throttle(switch(value)?),
                    "cursor" => Self::Cursor(value),
                    "home" => Self::HomeColor(value),
                    "dock" => Self::Dock(switch(value)?),
                    "hidden-widgets" => Self::HiddenWidgets(value),
                    "background-set" => Self::BackgroundSet(value),
                    "background-blur" => Self::BackgroundBlur(value),
                    "lookup-result" => Self::LookupResult(value),
                    "place-search" => Self::PlaceSearch(value),
                    "weather-place" => Self::WeatherPlace(value),
                    "clock-place" => Self::ClockPlace(value),
                    "export" => Self::Export(value),
                    "import-unlock" => Self::ImportUnlock(value),
                    "profile" => Self::Profile(value),
                    "vencord-data" => Self::VencordData(value),
                    _ => return None,
                }
            }
        };
        Some(message)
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
    fn backup_passwords_are_kept_exactly() {
        assert_eq!(PageMessage::parse("export:"), Some(PageMessage::Export("")));
        assert_eq!(
            PageMessage::parse("import-unlock: a:b "),
            Some(PageMessage::ImportUnlock(" a:b "))
        );
        assert_eq!(PageMessage::parse("import"), Some(PageMessage::Import));
    }

    #[test]
    fn account_requests_are_json() {
        assert_eq!(
            PageMessage::parse(r#"{"op":"list"}"#),
            Some(PageMessage::Account(accounts::Request::List))
        );
    }
}
