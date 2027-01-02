//! The dock: its saved state, card order and web view.

use std::{fs, io, path::Path};

use serde_json::{json, Value};
use tao::{event_loop::EventLoopProxy, window::Window};
use wry::{WebContext, WebView, WebViewBuilder, RGBA};

use crate::{
    alarm::Alarm,
    app::AppEvent,
    flavor, links,
    lookup::{self, Avatar},
    message, pane, places, prefs, region,
    saver::{self, Notes, Saved, Saver},
    siblings::{self, News},
    themes, userdata,
};

const HTML: &str = include_str!("dock.html");
/// Older versions gave the dock a browser of its own, with its profile here.
const OLD_PROFILE_DIR: &str = "dock";
const CARDS: [&str; 6] = ["time", "weather", "discord", "lookup", "notes", "timer"];
/// Cards that stay off until the user switches them on.
const OPT_IN: [&str; 2] = ["notes", "timer"];
pub const ON_KEY: &str = "dock";
pub const ORDER_KEY: &str = "dock-order";
pub const HIDDEN_KEY: &str = "dock-hidden";
pub const SIDE_KEY: &str = "dock-side";
pub const WEATHER_CARD: &str = "weather";
const MAX_TEXT_CHARS: usize = 200;
pub const NOTES_KEY: &str = "dock-notes";
pub const TIMER_KEY: &str = "dock-timer";
pub const MAX_NOTES_CHARS: usize = 4000;
const MAX_TIMER_MS: u64 = 24 * 60 * 60 * 1000;
/// Far beyond any real clock, and still exact as a JavaScript number.
const MAX_END_MS: u64 = 100_000_000_000_000;

/// Logical pixels.
pub const WIDTH: f64 = 320.0;

pub fn saved(data_dir: &Path) -> bool {
    userdata::get(data_dir, ON_KEY).is_some_and(|value| value == "on")
}

/// Whether the dock should be open. Full performance keeps it closed without forgetting it.
pub fn is_wanted(data_dir: &Path) -> bool {
    saved(data_dir) && !prefs::performance(data_dir)
}

pub fn save(data_dir: &Path, is_on: bool) -> io::Result<()> {
    prefs::set_switch(data_dir, ON_KEY, is_on)
}

/// Reads a list of cards like `weather,time`, with none named twice.
fn parse_cards(text: &str) -> Option<Vec<&'static str>> {
    let mut cards = Vec::with_capacity(CARDS.len());
    for part in text.trim().split(',') {
        let card = CARDS.iter().copied().find(|card| *card == part)?;
        if cards.contains(&card) {
            return None;
        }
        cards.push(card);
    }
    Some(cards)
}

/// Reads a card order. Cards it does not name, such as ones newer than the order, go last.
pub fn parse_order(text: &str) -> Option<Vec<&'static str>> {
    let mut order = parse_cards(text)?;
    for card in CARDS {
        if !order.contains(&card) {
            order.push(card);
        }
    }
    Some(order)
}

/// Splits a list like `time,+notes` into the switched-off cards and the opt-in cards switched on.
fn split_hidden(text: &str) -> Option<(Vec<&'static str>, Vec<&'static str>)> {
    let (on, off): (Vec<&str>, Vec<&str>) = text
        .trim()
        .split(',')
        .filter(|_| !text.trim().is_empty())
        .partition(|part| part.starts_with('+'));
    let cards = |parts: Vec<&str>| {
        if parts.is_empty() {
            Some(Vec::new())
        } else {
            parse_cards(&parts.join(","))
        }
    };
    let on = cards(on.iter().map(|part| &part[1..]).collect())?;
    on.iter().all(|card| OPT_IN.contains(card)).then_some(())?;
    Some((cards(off)?, on))
}

/// Reads the switched-off cards, as the settings menu sends them or as they are saved.
pub fn parse_hidden(text: &str) -> Option<Vec<&'static str>> {
    split_hidden(text).map(|(hidden, _)| hidden)
}

/// The cards off for a saved value. A list saved before a card existed, or no list at all,
/// does not switch an opt-in card on.
fn hidden_from(saved: Option<&str>) -> Vec<&'static str> {
    let (mut hidden, on) = saved.and_then(split_hidden).unwrap_or_default();
    for card in OPT_IN {
        if !on.contains(&card) && !hidden.contains(&card) {
            hidden.push(card);
        }
    }
    hidden
}

/// The saved form names opt-in cards only when they are on, as `+notes`, so that a list
/// which leaves them off reads the same as one from an older version.
fn stored_hidden(hidden: &[&str]) -> String {
    let off = hidden
        .iter()
        .filter(|card| !OPT_IN.contains(card))
        .map(|card| (*card).to_owned());
    let on = OPT_IN
        .iter()
        .filter(|card| !hidden.contains(card))
        .map(|card| format!("+{card}"));
    off.chain(on).collect::<Vec<_>>().join(",")
}

pub fn hidden(data_dir: &Path) -> Vec<&'static str> {
    hidden_from(userdata::get(data_dir, HIDDEN_KEY).as_deref())
}

/// Saves the switched-off cards chosen in the settings menu.
pub fn save_hidden(data_dir: &Path, hidden: &[&str]) -> io::Result<()> {
    userdata::set_later(data_dir, HIDDEN_KEY, &stored_hidden(hidden))
}

/// Checks the notes as a JSON string and returns them in the one-line form that is saved.
pub fn parse_notes(text: &str) -> Option<String> {
    // No character takes more than six bytes of JSON, so longer input is not worth reading.
    if text.len() > MAX_NOTES_CHARS * 6 + 2 {
        return None;
    }
    let notes: String = serde_json::from_str(text).ok()?;
    (notes.chars().count() <= MAX_NOTES_CHARS).then(|| Value::from(notes).to_string())
}

/// Reads notes the page wants saved, and the ones they were typed over.
fn parse_notes_change(text: &str) -> Option<Notes> {
    // Each of the two as long as above, and the names around them.
    if text.len() > 2 * (MAX_NOTES_CHARS * 6 + 2) + 20 {
        return None;
    }
    let value: Value = serde_json::from_str(text).ok()?;
    let field = |key: &str| {
        let text = value.get(key)?.as_str()?;
        (text.chars().count() <= MAX_NOTES_CHARS).then(|| text.to_owned())
    };
    Some(Notes {
        base: field("base")?,
        text: field("text")?,
    })
}

/// When a running timer ends.
pub fn timer_end(timer: &Value) -> Option<u64> {
    let is_running = timer.get("mode")?.as_str()? == "run";
    timer.get("end")?.as_u64().filter(|_| is_running)
}

/// Checks the timer's state and keeps only the fields its mode uses.
pub fn parse_timer(text: &str) -> Option<String> {
    let value: Value = serde_json::from_str(text).ok()?;
    let number = |key: &str, max: u64| value.get(key)?.as_u64().filter(|n| *n <= max);
    let total = number("total", MAX_TIMER_MS).filter(|total| *total >= 1000)?;
    let state = match value.get("mode")?.as_str()? {
        mode @ ("set" | "done") => json!({ "mode": mode, "total": total }),
        "run" => json!({ "mode": "run", "total": total, "end": number("end", MAX_END_MS)? }),
        "pause" => json!({ "mode": "pause", "total": total, "left": number("left", total)? }),
        _ => return None,
    };
    Some(state.to_string())
}

/// The saved notes and timer as JSON, or `null`.
fn saved_cards(data_dir: &Path) -> (String, String) {
    let saved = |key, parse: fn(&str) -> Option<String>| {
        userdata::get(data_dir, key)
            .and_then(|text| parse(&text))
            .unwrap_or_else(|| "null".to_owned())
    };
    (saved(NOTES_KEY, parse_notes), saved(TIMER_KEY, parse_timer))
}

/// The notes and timer for the page to start from. `unsaved` are notes that could not be saved
/// before the dock closed, which the page then tries again.
fn cards_startup(data_dir: &Path, unsaved: Option<String>) -> String {
    let (saved, timer) = saved_cards(data_dir);
    let is_unsaved = unsaved.is_some();
    let notes = unsaved.map_or(saved, |text| Value::from(text).to_string());
    format!("\nwindow.__nebulaNotes = {notes};\nwindow.__nebulaNotesUnsaved = {is_unsaved};\nwindow.__nebulaTimer = {timer};")
}

fn end_of(timer: &str) -> Option<u64> {
    timer_end(&serde_json::from_str(timer).ok()?)
}

/// Removes the browser profile older versions kept for the dock. It only held a cache.
pub fn remove_old_profile(data_dir: &Path) {
    let old = data_dir.join(OLD_PROFILE_DIR);
    if old.join("EBWebView").is_dir() {
        let _ = fs::remove_dir_all(old.join("EBWebView"));
        // Fails, as it should, if anything else is in there.
        let _ = fs::remove_dir(old);
    }
}

fn saved_order(data_dir: &Path) -> Vec<&'static str> {
    userdata::get(data_dir, ORDER_KEY)
        .and_then(|text| parse_order(&text))
        .unwrap_or_else(|| CARDS.to_vec())
}

/// The clock's place, or `null` for this PC's own time.
pub fn clock_json(data_dir: &Path) -> Value {
    places::saved(data_dir, places::CLOCK_KEY).map_or(Value::Null, |place| place.to_json())
}

/// Checks a profile reported by the page before it is shown in the dock.
pub fn clean_profile(text: &str) -> Option<String> {
    let value: Value = serde_json::from_str(text).ok()?;
    let field = |key: &str| value.get(key).and_then(Value::as_str).unwrap_or("").trim();
    let short = |key: &str| {
        let text = field(key);
        (text.chars().count() <= MAX_TEXT_CHARS).then_some(text)
    };
    let name = short("name").filter(|name| !name.is_empty())?;
    let id = lookup::parse_id(field("id")).map_or("", |_| field("id"));
    let avatar = Some(field("avatar")).filter(|url| links::is_discord_picture(url));
    Some(
        json!({
            "name": name,
            "username": short("username").unwrap_or(""),
            "id": id,
            "joined": short("joined").unwrap_or(""),
            "status": short("status").unwrap_or(""),
            "avatar": avatar.unwrap_or(""),
            "isSignedIn": value.get("isSignedIn").and_then(Value::as_bool).unwrap_or(true),
        })
        .to_string(),
    )
}

/// Tells the other windows about something that was saved.
fn tell_saved(what: &str, result: io::Result<()>) {
    match result {
        Ok(()) => siblings::tell(News::Cards),
        Err(e) => eprintln!("could not save {what}: {e}"),
    }
}

/// The edge of the window the dock is on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Side {
    Left,
    Right,
}

impl Side {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "left" => Some(Self::Left),
            "right" => Some(Self::Right),
            _ => None,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
        }
    }
}

pub fn side(data_dir: &Path) -> Side {
    userdata::get(data_dir, SIDE_KEY)
        .and_then(|text| Side::parse(&text))
        .unwrap_or(Side::Right)
}

pub struct Dock {
    // Declared first so the view is dropped before the context it uses.
    pub view: WebView,
    pub side: Side,
    alarm: Alarm,
    _context: WebContext,
}

/// The saved colours, as Discord's page sends them once it has loaded.
fn first_palette(data_dir: &Path) -> Value {
    let (bg, accent) = themes::colors(data_dir);
    json!({
        "bg": bg,
        "accent": accent,
        "glass": prefs::glass(data_dir),
        "look": prefs::glass_look(data_dir),
    })
}

impl Dock {
    pub fn open(
        window: &Window,
        data_dir: &Path,
        background: RGBA,
        is_locked: bool,
        saver: &Saver,
        proxy: EventLoopProxy<AppEvent>,
    ) -> wry::Result<Self> {
        // The same profile and arguments as Discord's pane, so both share one browser.
        let mut context = WebContext::new(Some(data_dir.to_path_buf()));
        let side = side(data_dir);
        let startup = format!(
            "window.__nebulaCursor = {};\nwindow.__nebulaCursorPicture = {};\nwindow.__nebulaSide = {};\nwindow.__nebulaFont = {};\nwindow.__nebulaDockOrder = {};\nwindow.__nebulaHidden = {};\nwindow.__nebulaClockPlace = {};\nwindow.__nebulaRegion = {};\nwindow.__nebulaIsLocked = {is_locked};\nwindow.__nebulaFirstPalette = {};",
            Value::from(prefs::cursor(data_dir)),
            Value::from(prefs::cursor_picture(data_dir)),
            Value::from(side.id()),
            Value::from(prefs::font(data_dir)),
            Value::from(saved_order(data_dir)),
            Value::from(hidden(data_dir)),
            clock_json(data_dir),
            region::json(),
            first_palette(data_dir),
        ) + &cards_startup(data_dir, saver.unsaved_notes());
        let due_proxy = proxy.clone();
        let alarm = Alarm::start(move |end| {
            let _ = due_proxy.send_event(AppEvent::TimerDue(end));
        });
        alarm.set(end_of(&saved_cards(data_dir).1));
        let (save_dir, saver, page_alarm) = (data_dir.to_path_buf(), saver.clone(), alarm.clone());
        let builder = WebViewBuilder::with_web_context(&mut context)
            .with_html(pane::html_with_startup(HTML, &startup))
            .with_bounds(pane::dock_rect(window, side))
            .with_background_color(background)
            .with_devtools(flavor::HAS_DEVTOOLS)
            // Typing belongs to Discord, so opening the dock must not take the keyboard.
            .with_focused(false)
            // A link or file dropped on the dock must not replace it.
            .with_navigation_handler(|url| links::is_built_in(&url))
            .with_new_window_req_handler(|url| {
                links::open_in_browser(&url);
                false
            })
            .with_ipc_handler(move |request| {
                let body = request.body().as_str();
                if body == "dock:ready" {
                    let _ = proxy.send_event(AppEvent::DockReady);
                } else if body == "dock:focus" {
                    let _ = proxy.send_event(AppEvent::DockFocused);
                } else if body == "fullscreen:toggle" {
                    let _ = proxy.send_event(AppEvent::DockFullscreen);
                } else if let Some(edge) =
                    body.strip_prefix("resize:").and_then(message::parse_edge)
                {
                    let _ = proxy.send_event(AppEvent::DockResize(edge));
                } else if let Some(id) = body.strip_prefix("lookup:") {
                    if lookup::parse_id(id).is_some() {
                        let _ = proxy.send_event(AppEvent::Lookup(id.to_owned()));
                    }
                } else if let Some(avatar) =
                    body.strip_prefix("avatar-save:").and_then(Avatar::parse)
                {
                    let _ = proxy.send_event(AppEvent::SaveAvatar(avatar));
                } else if let Some(order) = body.strip_prefix("dock-order:").and_then(parse_order) {
                    let dir = save_dir.clone();
                    saver.run(move || {
                        let saved = userdata::set(&dir, ORDER_KEY, &order.join(","));
                        tell_saved("the dock order", saved);
                    });
                } else if let Some(change) = body.strip_prefix("notes-set:") {
                    let proxy = proxy.clone();
                    let done = move |saved: Saved| {
                        if saved.result.is_ok() {
                            siblings::tell(News::Cards);
                        }
                        let _ = proxy.send_event(AppEvent::NotesSaved(saved));
                    };
                    match parse_notes_change(change) {
                        Some(notes) => saver.save_notes(&save_dir, notes, done),
                        None => done(Saved {
                            sent: String::new(),
                            result: Err("These notes cannot be saved.".into()),
                        }),
                    }
                } else if let Some(timer) = body.strip_prefix("timer-set:").and_then(parse_timer) {
                    page_alarm.set(end_of(&timer));
                    let dir = save_dir.clone();
                    saver.run(move || tell_saved("the timer", saver::save_timer(&dir, &timer)));
                } else if let Some(end) = body.strip_prefix("timer-done:") {
                    if let Ok(end) = end.parse() {
                        let (dir, proxy) = (save_dir.clone(), proxy.clone());
                        saver.run(move || {
                            let result = saver::finish_timer(&dir, end);
                            // Two alarms are better than none.
                            if *result.as_ref().unwrap_or(&true) {
                                let _ = proxy.send_event(AppEvent::Chime);
                                tell_saved("the timer", result.map(|_| ()));
                            }
                        });
                    }
                } else if body == "cards:get" {
                    let _ = proxy.send_event(AppEvent::CardsWanted);
                }
            });
        let view = pane::with_browser_args(builder).build_as_child(window)?;
        Ok(Self {
            view,
            side,
            alarm,
            _context: context,
        })
    }

    pub fn send_cursor(&self, data_dir: &Path) {
        let id = Value::from(prefs::cursor(data_dir));
        let picture = Value::from(prefs::cursor_picture(data_dir));
        self.call("__nebulaSetCursor", &format!("{id}, {picture}"));
    }

    /// The caller lays the window out again, which moves the view.
    pub fn set_side(&mut self, side: Side) {
        self.side = side;
        self.call("__nebulaSetSide", &Value::from(side.id()).to_string());
    }

    /// Says what came of saving the notes.
    pub fn send_notes_saved(&self, saved: &Saved) {
        let (text, error) = match &saved.result {
            Ok(text) => (Some(text), None),
            Err(e) => (None, Some(e)),
        };
        let reply = json!({ "sent": saved.sent, "text": text, "error": error });
        self.call("__nebulaNotesSaved", &reply.to_string());
    }

    /// Shows the card order, notes and timer another window saved.
    pub fn send_cards(&self, data_dir: &Path) {
        let order = Value::from(saved_order(data_dir));
        self.call("__nebulaSetOrder", &order.to_string());
        let (notes, timer) = saved_cards(data_dir);
        self.alarm.set(end_of(&timer));
        self.call("__nebulaCards", &format!("{notes}, {timer}"));
    }

    /// Calls one of the dock page's `window.__nebula*` functions.
    pub fn call(&self, function: &str, argument: &str) {
        let _ = self
            .view
            .evaluate_script(&pane::page_call(function, argument));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card_order_keeps_new_cards_and_refuses_bad_ones() {
        assert_eq!(
            parse_order("weather,lookup,timer,time,notes,discord\n"),
            Some(vec![
                "weather", "lookup", "timer", "time", "notes", "discord"
            ])
        );
        // Saved before the lookup card existed.
        assert_eq!(
            parse_order("weather,time,discord"),
            Some(vec![
                "weather", "time", "discord", "lookup", "notes", "timer"
            ])
        );
        assert_eq!(
            parse_order("time").map(|cards| cards.len()),
            Some(CARDS.len())
        );
        assert_eq!(parse_order("time,time,discord"), None);
        assert_eq!(parse_order("time,weather,discord,x"), None);
        assert_eq!(parse_order("time,weather,../evil"), None);
        assert_eq!(parse_order(""), None);
    }

    #[test]
    fn any_card_can_be_hidden() {
        assert_eq!(parse_hidden(""), Some(vec![]));
        assert_eq!(parse_hidden("time,lookup"), Some(vec!["time", "lookup"]));
        assert_eq!(
            parse_hidden("time,weather,discord,lookup,notes,timer").map(|cards| cards.len()),
            Some(CARDS.len())
        );
        assert_eq!(parse_hidden("time,evil"), None);
        assert_eq!(parse_hidden("time,+notes"), Some(vec!["time"]));
        assert_eq!(parse_hidden("+time"), None);
        assert_eq!(parse_hidden("+notes,+notes"), None);
        assert_eq!(parse_hidden("+"), None);
    }

    #[test]
    fn new_cards_stay_off_until_switched_on() {
        // Nothing saved, a list from an older version, and a damaged one.
        assert_eq!(hidden_from(None), ["notes", "timer"]);
        assert_eq!(hidden_from(Some("")), ["notes", "timer"]);
        assert_eq!(
            hidden_from(Some("time,lookup")),
            ["time", "lookup", "notes", "timer"]
        );
        assert_eq!(hidden_from(Some("evil")), ["notes", "timer"]);

        for hidden in [
            &[][..],
            &["notes", "timer"],
            &["time", "timer"],
            &["weather", "notes"],
        ] {
            let mut read = hidden_from(Some(&stored_hidden(hidden)));
            read.sort_unstable();
            let mut wanted = hidden.to_vec();
            wanted.sort_unstable();
            assert_eq!(read, wanted);
        }
        // Older versions can still read a list that leaves the new cards off.
        assert_eq!(stored_hidden(&["time", "notes", "timer"]), "time");
    }

    #[test]
    fn saved_cards_survive_the_settings_file() {
        let dir = userdata::Scratch::new("dock");
        assert_eq!(hidden(&dir), ["notes", "timer"]);
        save_hidden(&dir, &["weather"]).unwrap();
        assert_eq!(hidden(&dir), ["weather"]);

        let typed = "a=b\r\n  second line \u{2028} \"</script>\" 🌙 ";
        let sent = Value::from(typed).to_string();
        userdata::set(&dir, NOTES_KEY, &parse_notes(&sent).unwrap()).unwrap();
        let read: String = serde_json::from_str(&userdata::get(&dir, NOTES_KEY).unwrap()).unwrap();
        assert_eq!(read, typed);
        assert!(cards_startup(&dir, None).contains("window.__nebulaTimer = null;"));
        // Ones that could not be saved are newer.
        let startup = cards_startup(&dir, Some("new".into()));
        assert!(startup.contains("__nebulaNotes = \"new\";\nwindow.__nebulaNotesUnsaved = true;"));
    }

    #[test]
    fn notes_are_a_short_string() {
        let json = |text: String| Value::from(text).to_string();
        assert_eq!(parse_notes("\"\""), Some("\"\"".to_owned()));
        assert!(parse_notes(&json("é".repeat(MAX_NOTES_CHARS))).is_some());
        assert!(parse_notes(&json("\u{1}".repeat(MAX_NOTES_CHARS))).is_some());
        assert_eq!(parse_notes(&json("a".repeat(MAX_NOTES_CHARS + 1))), None);
        assert_eq!(parse_notes("5"), None);
        assert_eq!(parse_notes("{\"a\":1}"), None);
        assert_eq!(parse_notes("plain"), None);
    }

    #[test]
    fn timer_state_is_checked() {
        for ok in [
            r#"{"mode":"set","total":60000}"#,
            r#"{"mode":"done","total":60000}"#,
            r#"{"end":1800000000000,"mode":"run","total":60000}"#,
            r#"{"left":1500,"mode":"pause","total":60000}"#,
        ] {
            assert_eq!(parse_timer(ok).as_deref(), Some(ok));
        }
        assert_eq!(
            parse_timer(r#"{"mode":"set","total":60000,"x":"y"}"#).as_deref(),
            Some(r#"{"mode":"set","total":60000}"#)
        );
        for bad in [
            r#"{"mode":"set","total":0}"#,
            r#"{"mode":"set","total":86400001}"#,
            r#"{"mode":"set","total":1.5e4}"#,
            r#"{"mode":"run","total":60000}"#,
            r#"{"mode":"run","total":60000,"end":-1}"#,
            r#"{"mode":"pause","total":60000,"left":60001}"#,
            r#"{"mode":"go","total":60000}"#,
            "null",
        ] {
            assert_eq!(parse_timer(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_change_of_notes_has_both_versions() {
        let change = |base: &str, text: &str| {
            parse_notes_change(&json!({ "base": base, "text": text }).to_string())
        };
        let notes = change("a", "a\nb").unwrap();
        assert_eq!((notes.base.as_str(), notes.text.as_str()), ("a", "a\nb"));
        let longest = "\u{1}".repeat(MAX_NOTES_CHARS);
        assert!(change(&longest, &longest).is_some());
        assert_eq!(change("", &"a".repeat(MAX_NOTES_CHARS + 1)), None);
        for bad in ["\"a\"", r#"{"text":"a"}"#, r#"{"base":1,"text":"a"}"#, ""] {
            assert_eq!(parse_notes_change(bad), None, "{bad}");
        }
    }

    #[test]
    fn only_a_running_timer_has_an_end() {
        let end = |text: &str| end_of(&parse_timer(text).unwrap());
        assert_eq!(end(r#"{"mode":"run","total":60000,"end":5}"#), Some(5));
        assert_eq!(end(r#"{"mode":"done","total":60000,"end":5}"#), None);
        assert_eq!(end_of("null"), None);
    }

    /// The part of `page` between the first `start` and the `end` after it.
    fn between<'a>(page: &'a str, start: &str, end: &str) -> &'a str {
        let rest = page.split_once(start).expect(start).1;
        rest.split_once(end).expect(end).0
    }

    /// Nebula's pages each have lists of their own, which have to name the same things.
    #[test]
    fn the_pages_know_every_card_and_cursor() {
        let chrome = include_str!("chrome.js").replace('\r', "");
        let setup = include_str!("setup.html").replace('\r', "");
        let dock = HTML.replace('\r', "");

        let ids = |list: &str| -> Vec<String> {
            list.split("{ id: \"")
                .skip(1)
                .map(|entry| entry.split('"').next().unwrap().to_owned())
                .collect()
        };
        let widgets = between(&chrome, "var WIDGETS = [", "\n  ];");
        assert_eq!(ids(widgets), CARDS);
        assert_eq!(between(&setup, "var WIDGETS = [", "\n  ];"), widgets);
        let names = between(&dock, "var CARD_NAMES = {", "};");
        for card in CARDS {
            assert!(names.contains(&format!("{card}: \"")), "{card}");
            assert!(dock.contains(&format!("data-card=\"{card}\">")), "{card}");
        }

        let cursors = between(&chrome, "var CURSORS = [", "\n  ];");
        assert_eq!(between(&setup, "var CURSORS = [", "\n  ];"), cursors);
        // The first is the system's own, which is not drawn.
        let shapes = between(&dock, "var CURSOR_SHAPES = {", "\n    };");
        for (id, entry) in ids(cursors)
            .iter()
            .zip(cursors.split("{ id: ").skip(1))
            .skip(1)
        {
            let shape = between(entry, "shape: '", "'");
            assert!(shapes.contains(&format!("{id}: '{shape}'")), "{id}");
        }
    }

    #[test]
    fn a_profile_keeps_only_what_the_card_shows() {
        let text = r#"{"name":" kil ","id":"80351110224678912","avatar":"https://cdn.discordapp.com/a.png",
            "status":"Signed in","isSignedIn":false,"evil":1}"#;
        let profile: Value = serde_json::from_str(&clean_profile(text).unwrap()).unwrap();
        assert_eq!(profile["name"], "kil");
        assert_eq!(profile["id"], "80351110224678912");
        assert_eq!(profile["avatar"], "https://cdn.discordapp.com/a.png");
        assert_eq!(profile["isSignedIn"], false);
        assert!(profile.get("evil").is_none());
        let text = r#"{"name":"kil","id":"x","avatar":"https://example.com/a.png"}"#;
        let profile: Value = serde_json::from_str(&clean_profile(text).unwrap()).unwrap();
        assert_eq!(
            (&profile["id"], &profile["avatar"]),
            (&json!(""), &json!(""))
        );
    }

    #[test]
    fn profile_needs_a_name() {
        assert_eq!(clean_profile(r#"{"name":"  "}"#), None);
        assert_eq!(clean_profile(r#"{"avatar":"x"}"#), None);
        assert_eq!(clean_profile(r#"["kil"]"#), None);
        assert_eq!(clean_profile("not json"), None);
    }

    #[test]
    fn card_lists_with_stray_separators_are_refused() {
        for text in ["time,", ",time", "time,,weather", "time, weather", "Time"] {
            assert_eq!(parse_order(text), None, "{text}");
            assert_eq!(parse_hidden(text), None, "{text}");
        }
        assert_eq!(parse_hidden(" \n"), Some(vec![]));
        assert_eq!(parse_hidden("+notes,+timer"), Some(vec![]));
        assert_eq!(hidden_from(Some("+notes")), ["timer"]);
        assert_eq!(hidden_from(Some("+timer,weather")), ["weather", "notes"]);
    }

    #[test]
    fn an_older_or_damaged_order_still_names_every_card() {
        let dir = userdata::Scratch::new("dock-order");
        assert_eq!(saved_order(&dir), CARDS);
        userdata::set(&dir, ORDER_KEY, "discord,weather,time,lookup").unwrap();
        assert_eq!(
            saved_order(&dir),
            ["discord", "weather", "time", "lookup", "notes", "timer"]
        );
        userdata::set(&dir, ORDER_KEY, "discord,discord").unwrap();
        assert_eq!(saved_order(&dir), CARDS);
    }

    #[test]
    fn timer_limits_are_inclusive_and_types_are_strict() {
        for ok in [
            r#"{"mode":"set","total":1000}"#,
            r#"{"mode":"set","total":86400000}"#,
            r#"{"left":0,"mode":"pause","total":60000}"#,
            r#"{"left":60000,"mode":"pause","total":60000}"#,
            r#"{"end":100000000000000,"mode":"run","total":60000}"#,
        ] {
            assert_eq!(parse_timer(ok).as_deref(), Some(ok));
        }
        for bad in [
            r#"{"mode":"set","total":999}"#,
            r#"{"mode":"set","total":"60000"}"#,
            r#"{"mode":"set","total":-60000}"#,
            r#"{"mode":"set","total":18446744073709551616}"#,
            r#"{"mode":"run","total":60000,"end":100000000000001}"#,
            r#"{"mode":"pause","total":60000}"#,
            r#"{"total":60000}"#,
            r#"{"mode":1,"total":60000}"#,
            r#"[{"mode":"set","total":60000}]"#,
            r#"{"mode":"set","total":60000"#,
            "",
        ] {
            assert_eq!(parse_timer(bad), None, "{bad}");
        }
    }

    #[test]
    fn broken_notes_are_refused() {
        for bad in [
            "",
            "null",
            "\"open",
            "\"a\" \"b\"",
            r#"["a"]"#,
            r#""\ud800""#,
        ] {
            assert_eq!(parse_notes(bad), None, "{bad}");
        }
        // Counted as characters, not bytes or UTF-16 units.
        let moons = Value::from("\u{1f319}".repeat(MAX_NOTES_CHARS)).to_string();
        assert!(parse_notes(&moons).is_some());
        let spaces = " ".repeat(MAX_NOTES_CHARS * 6 + 1);
        assert_eq!(parse_notes(&format!("\"\"{spaces}")), None);
    }

    #[test]
    fn saved_cards_cannot_break_out_of_the_page() {
        let dir = userdata::Scratch::new("dock-page");
        userdata::set(&dir, NOTES_KEY, r#""</script><b>""#).unwrap();
        userdata::set(&dir, TIMER_KEY, r#"{"mode":"set","total":1}"#).unwrap();
        let startup = cards_startup(&dir, None);
        assert!(startup.contains("window.__nebulaTimer = null;"));
        let page = pane::html_with_startup("<head>", &startup);
        assert_eq!(page.matches("</script>").count(), 1, "{page}");
        userdata::set(&dir, NOTES_KEY, "alert(1)").unwrap();
        assert!(cards_startup(&dir, None).contains("window.__nebulaNotes = null;"));
    }
}
