//! The right dock: its saved state, card order and web view.

use std::{io, path::Path};

use serde_json::Value;
use tao::{event_loop::EventLoopProxy, window::Window};
use wry::{WebContext, WebView, WebViewBuilder, RGBA};

use crate::{app::AppEvent, flavor, pane, places, prefs, userdata};

const HTML: &str = include_str!("dock.html");
const PROFILE_DIR: &str = "dock";
const CARDS: [&str; 3] = ["time", "weather", "discord"];
const MAX_NAME_CHARS: usize = 200;

/// Logical pixels.
pub const WIDTH: f64 = 320.0;

pub fn saved(data_dir: &Path) -> bool {
    userdata::get(data_dir, "dock").is_some_and(|value| value == "on")
}

pub fn save(data_dir: &Path, is_on: bool) -> io::Result<()> {
    prefs::set_switch(data_dir, "dock", is_on)
}

/// Reads a card order like `weather,time,discord`. It must name every card exactly once.
pub fn parse_order(text: &str) -> Option<Vec<&'static str>> {
    let mut order = Vec::with_capacity(CARDS.len());
    for part in text.trim().split(',') {
        let card = CARDS.iter().copied().find(|card| *card == part)?;
        if order.contains(&card) {
            return None;
        }
        order.push(card);
    }
    (order.len() == CARDS.len()).then_some(order)
}

fn saved_order(data_dir: &Path) -> Vec<&'static str> {
    userdata::get(data_dir, "dock-order")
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
    let name = value.as_object()?.get("name")?.as_str()?;
    if name.trim().is_empty() || name.chars().count() > MAX_NAME_CHARS {
        return None;
    }
    Some(value.to_string())
}

pub struct Dock {
    // Declared first so the view is dropped before the context it uses.
    pub view: WebView,
    _context: WebContext,
}

impl Dock {
    pub fn open(
        window: &Window,
        data_dir: &Path,
        background: RGBA,
        proxy: EventLoopProxy<AppEvent>,
    ) -> wry::Result<Self> {
        let mut context = WebContext::new(Some(data_dir.join(PROFILE_DIR)));
        let startup = format!(
            "window.__nebulaCursor = {};\nwindow.__nebulaDockOrder = {};\nwindow.__nebulaClockPlace = {};",
            Value::from(prefs::cursor(data_dir)),
            Value::from(saved_order(data_dir)),
            clock_json(data_dir),
        );
        let save_dir = data_dir.to_path_buf();
        let view = WebViewBuilder::with_web_context(&mut context)
            .with_html(pane::html_with_startup(HTML, &startup))
            .with_bounds(pane::dock_rect(window))
            .with_background_color(background)
            .with_devtools(flavor::HAS_DEVTOOLS)
            // Typing belongs to Discord, so opening the dock must not take the keyboard.
            .with_focused(false)
            .with_ipc_handler(move |request| {
                let body = request.body().as_str();
                if body == "dock:ready" {
                    let _ = proxy.send_event(AppEvent::DockReady);
                } else if let Some(order) = body.strip_prefix("dock-order:").and_then(parse_order) {
                    if let Err(e) = userdata::set(&save_dir, "dock-order", &order.join(",")) {
                        eprintln!("could not save the dock order: {e}");
                    }
                }
            })
            .build_as_child(window)?;
        Ok(Self {
            view,
            _context: context,
        })
    }

    /// Calls one of the dock page's `window.__nebula*` functions.
    pub fn call(&self, function: &str, argument: &str) {
        let _ = self.view.evaluate_script(&format!(
            "window.{function} && window.{function}({argument});"
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card_order_must_name_every_card_once() {
        assert_eq!(
            parse_order("weather,time,discord\n"),
            Some(vec!["weather", "time", "discord"])
        );
        assert_eq!(parse_order("time,time,discord"), None);
        assert_eq!(parse_order("time,weather"), None);
        assert_eq!(parse_order("time,weather,discord,x"), None);
        assert_eq!(parse_order("time,weather,../evil"), None);
        assert_eq!(parse_order(""), None);
    }

    #[test]
    fn profile_needs_a_name() {
        let ok = clean_profile(r#"{"name":"kil","avatar":"https://x/y.png"}"#).unwrap();
        assert!(ok.contains("\"name\":\"kil\""));
        assert_eq!(clean_profile(r#"{"name":"  "}"#), None);
        assert_eq!(clean_profile(r#"{"avatar":"x"}"#), None);
        assert_eq!(clean_profile(r#"["kil"]"#), None);
        assert_eq!(clean_profile("not json"), None);
    }
}
