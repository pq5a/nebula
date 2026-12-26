//! Saved appearance and behaviour settings, and how they are handed to the pages.

use std::{io, path::Path};

use serde_json::{json, Value};

use crate::{background, dock, places, themes, userdata};

const CURSORS: [&str; 5] = ["system", "cross", "dot", "ring", "corners"];

/// Colours for the Discord home button. "default" leaves Discord's own logo.
const HOME_COLORS: [&str; 11] = [
    "default", "blue", "red", "green", "purple", "orange", "pink", "teal", "yellow", "white",
    "black",
];

fn find_known(known: &[&'static str], text: &str) -> Option<&'static str> {
    let text = text.trim();
    known.iter().copied().find(|id| *id == text)
}

pub fn known_cursor(id: &str) -> Option<&'static str> {
    find_known(&CURSORS, id)
}

pub fn known_home_color(id: &str) -> Option<&'static str> {
    find_known(&HOME_COLORS, id)
}

pub fn cursor(data_dir: &Path) -> &'static str {
    userdata::get(data_dir, "cursor")
        .and_then(|id| known_cursor(&id))
        .unwrap_or(CURSORS[0])
}

fn home_color(data_dir: &Path) -> &'static str {
    userdata::get(data_dir, "home-color")
        .and_then(|id| known_home_color(&id))
        .unwrap_or(HOME_COLORS[0])
}

/// On unless explicitly turned off.
pub fn throttle(data_dir: &Path) -> bool {
    userdata::get(data_dir, "throttle").is_none_or(|value| value != "off")
}

pub fn glass(data_dir: &Path) -> bool {
    userdata::get(data_dir, "glass").is_some_and(|value| value == "on")
}

pub fn vencord(data_dir: &Path) -> bool {
    userdata::get(data_dir, "no-vencord").is_none()
}

pub fn set_switch(data_dir: &Path, key: &str, is_on: bool) -> io::Result<()> {
    userdata::set(data_dir, key, if is_on { "on" } else { "off" })
}

/// Everything the Discord page needs to draw itself.
pub fn page_settings(data_dir: &Path, dock_on: bool) -> Value {
    let custom = themes::saved_custom(data_dir)
        .map(|colors| json!({ "bg": colors.bg, "accent": colors.accent }));
    json!({
        "theme": themes::saved_theme(data_dir),
        "custom": custom,
        "throttle": throttle(data_dir),
        "cursor": cursor(data_dir),
        "glass": glass(data_dir),
        "home": home_color(data_dir),
        "dock": dock_on,
        "hiddenWidgets": dock::hidden(data_dir),
        "blur": background::blur(data_dir),
        "weatherPlace": places::saved(data_dir, places::WEATHER_KEY).map(|place| place.to_json()),
        "clockPlace": places::saved(data_dir, places::CLOCK_KEY).map(|place| place.to_json()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_cursors_are_accepted() {
        assert_eq!(known_cursor("cross"), Some("cross"));
        assert_eq!(known_cursor("corners\n"), Some("corners"));
        assert_eq!(known_cursor("Cross"), None);
        assert_eq!(known_cursor("../evil"), None);
        assert_eq!(known_cursor(""), None);
    }

    #[test]
    fn only_known_home_colours_are_accepted() {
        assert_eq!(known_home_color("blue"), Some("blue"));
        assert_eq!(known_home_color("default\n"), Some("default"));
        assert_eq!(known_home_color("#ff0000"), None);
        assert_eq!(known_home_color("blue\";alert(1)//"), None);
    }
}
