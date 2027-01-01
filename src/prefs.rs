//! Saved appearance and behaviour settings, and how they are handed to the pages.

use std::{io, path::Path};

use serde_json::{json, Value};

use crate::{background, dock, flavor, lock, places, startup, themes, userdata};

pub const ZOOM_KEY: &str = "zoom";
pub const ON_TOP_KEY: &str = "on-top";
pub const CLOSE_TO_TRAY_KEY: &str = "close-to-tray";
pub const BADGE_KEY: &str = "badge";
pub const CLOCK_HOURS_KEY: &str = "clock-hours";
pub const TEMP_UNIT_KEY: &str = "temp-unit";
pub const PERFORMANCE_KEY: &str = "performance";
pub const GLASS_LOOK_KEY: &str = "glass-look";

/// Percent.
const DEFAULT_ZOOM: u32 = 100;
const ZOOM_RANGE: std::ops::RangeInclusive<u32> = 50..=200;
/// Blur in pixels, then opacity, colour and shine in percent. `GLASS_SLIDERS` in chrome.js has the same.
const DEFAULT_GLASS_LOOK: [u32; 4] = [24, 50, 100, 100];
const MAX_GLASS_LOOK: [u32; 4] = [60, 100, 200, 200];
/// "auto" follows Windows.
const CLOCK_HOURS: [&str; 3] = ["auto", "12", "24"];
const TEMP_UNITS: [&str; 2] = ["c", "f"];

const CURSORS: [&str; 5] = ["system", "cross", "dot", "ring", "corners"];

/// The user's own picture for the home button, as the small data URL the page made.
pub const HOME_PICTURE_KEY: &str = "home-picture";
const MAX_HOME_PICTURE_BYTES: usize = 128 * 1024;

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

pub fn is_home_picture(data_url: &str) -> bool {
    background::is_image_within(data_url, MAX_HOME_PICTURE_BYTES)
}

pub fn known_clock_hours(id: &str) -> Option<&'static str> {
    find_known(&CLOCK_HOURS, id)
}

pub fn known_temp_unit(id: &str) -> Option<&'static str> {
    find_known(&TEMP_UNITS, id)
}

fn clock_hours(data_dir: &Path) -> &'static str {
    userdata::get(data_dir, CLOCK_HOURS_KEY)
        .and_then(|id| known_clock_hours(&id))
        .unwrap_or(CLOCK_HOURS[0])
}

fn temp_unit(data_dir: &Path) -> &'static str {
    userdata::get(data_dir, TEMP_UNIT_KEY)
        .and_then(|id| known_temp_unit(&id))
        .unwrap_or(TEMP_UNITS[0])
}

/// How the dock writes times and temperatures.
pub fn units_json(data_dir: &Path) -> Value {
    json!({ "hours": clock_hours(data_dir), "temp": temp_unit(data_dir) })
}

pub fn parse_zoom(text: &str) -> Option<u32> {
    text.trim()
        .parse()
        .ok()
        .filter(|percent| ZOOM_RANGE.contains(percent))
}

pub fn zoom(data_dir: &Path) -> u32 {
    userdata::get(data_dir, ZOOM_KEY)
        .and_then(|text| parse_zoom(&text))
        .unwrap_or(DEFAULT_ZOOM)
}

fn is_on(data_dir: &Path, key: &str) -> bool {
    userdata::get(data_dir, key).is_some_and(|value| value == "on")
}

pub fn on_top(data_dir: &Path) -> bool {
    is_on(data_dir, ON_TOP_KEY)
}

pub fn close_to_tray(data_dir: &Path) -> bool {
    is_on(data_dir, CLOSE_TO_TRAY_KEY)
}

/// Full performance: no themes, background picture, dock or other looks. They stay saved, so
/// turning it off brings them back.
pub fn performance(data_dir: &Path) -> bool {
    is_on(data_dir, PERFORMANCE_KEY)
}

/// On unless explicitly turned off.
pub fn badge(data_dir: &Path) -> bool {
    userdata::get(data_dir, BADGE_KEY).is_none_or(|value| value != "off")
}

pub fn cursor(data_dir: &Path) -> &'static str {
    userdata::get(data_dir, "cursor")
        .and_then(|id| known_cursor(&id))
        .unwrap_or(CURSORS[0])
}

/// Whether the home button shows Nebula's logo instead of Discord's.
fn home_logo(data_dir: &Path) -> bool {
    userdata::get(data_dir, "home-logo").is_some_and(|value| value == "on")
}

fn home_picture(data_dir: &Path) -> Option<String> {
    userdata::get(data_dir, HOME_PICTURE_KEY).filter(|picture| is_home_picture(picture))
}

/// An empty `picture` goes back to the logo.
pub fn save_home_picture(data_dir: &Path, picture: &str) -> io::Result<()> {
    if picture.is_empty() {
        userdata::remove(data_dir, HOME_PICTURE_KEY)
    } else {
        userdata::set(data_dir, HOME_PICTURE_KEY, picture)
    }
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

pub fn is_glass_look(look: &[u32; 4]) -> bool {
    look.iter()
        .zip(MAX_GLASS_LOOK)
        .all(|(value, max)| *value <= max)
}

/// Reads the four glass sliders, like `24,50,100,100`.
pub fn parse_glass_look(text: &str) -> Option<[u32; 4]> {
    let values: Vec<u32> = text
        .split(',')
        .map(|value| value.trim().parse().ok())
        .collect::<Option<_>>()?;
    values.try_into().ok().filter(is_glass_look)
}

pub fn save_glass_look(data_dir: &Path, look: [u32; 4]) -> io::Result<()> {
    userdata::set(
        data_dir,
        GLASS_LOOK_KEY,
        &look.map(|v| v.to_string()).join(","),
    )
}

pub fn glass_look(data_dir: &Path) -> [u32; 4] {
    userdata::get(data_dir, GLASS_LOOK_KEY)
        .and_then(|text| parse_glass_look(&text))
        .unwrap_or(DEFAULT_GLASS_LOOK)
}

/// The background picture also behind the server list, sidebars and profile panel.
pub fn wall_sides(data_dir: &Path) -> bool {
    userdata::get(data_dir, "wall-sides").is_some_and(|value| value == "on")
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
        "performance": performance(data_dir),
        "throttle": throttle(data_dir),
        "cursor": cursor(data_dir),
        "glass": glass(data_dir),
        "glassLook": glass_look(data_dir),
        "wallSides": wall_sides(data_dir),
        "home": home_color(data_dir),
        "homeLogo": home_logo(data_dir),
        "homePicture": home_picture(data_dir),
        "dock": dock_on,
        "hiddenWidgets": dock::hidden(data_dir),
        "blur": background::blur(data_dir),
        "weatherPlace": places::saved(data_dir, places::WEATHER_KEY).map(|place| place.to_json()),
        "clockPlace": places::saved(data_dir, places::CLOCK_KEY).map(|place| place.to_json()),
        "zoom": zoom(data_dir),
        "onTop": on_top(data_dir),
        "closeToTray": close_to_tray(data_dir),
        "startup": startup::is_enabled(),
        "badge": badge(data_dir),
        "clockHours": clock_hours(data_dir),
        "tempUnit": temp_unit(data_dir),
        "hasPin": lock::is_set(data_dir),
        "version": env!("CARGO_PKG_VERSION"),
        "canUpdate": flavor::CHECKS_FOR_UPDATES,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_stays_in_range() {
        assert_eq!(parse_zoom("50"), Some(50));
        assert_eq!(parse_zoom("200\n"), Some(200));
        for text in ["49", "201", "-100", "1e2", "100.5", ""] {
            assert_eq!(parse_zoom(text), None, "{text}");
        }
    }

    #[test]
    fn a_new_user_gets_the_defaults() {
        let dir = std::env::temp_dir().join(format!("nebula-prefs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let settings = page_settings(&dir, false);
        for (key, value) in [
            ("zoom", json!(100)),
            ("onTop", json!(false)),
            ("closeToTray", json!(false)),
            ("performance", json!(false)),
            ("badge", json!(true)),
            ("clockHours", json!("auto")),
            ("tempUnit", json!("c")),
            ("glassLook", json!([24, 50, 100, 100])),
        ] {
            assert_eq!(settings[key], value, "{key}");
        }
        assert_eq!(units_json(&dir), json!({ "hours": "auto", "temp": "c" }));

        set_switch(&dir, BADGE_KEY, false).unwrap();
        set_switch(&dir, CLOSE_TO_TRAY_KEY, true).unwrap();
        assert!(!badge(&dir) && close_to_tray(&dir));
    }

    #[test]
    fn glass_sliders_stay_in_range() {
        assert_eq!(parse_glass_look("0,0,0,0"), Some([0; 4]));
        assert_eq!(parse_glass_look("60,100,200,200\n"), Some(MAX_GLASS_LOOK));
        for text in [
            "61,50,100,100",
            "24,101,100,100",
            "24,50,100",
            "24,50,100,100,1",
            "24,-1,0,0",
            "a,b,c,d",
            "",
        ] {
            assert_eq!(parse_glass_look(text), None, "{text}");
        }

        let dir = std::env::temp_dir().join(format!("nebula-prefs-glass-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        save_glass_look(&dir, [10, 80, 150, 0]).unwrap();
        assert_eq!(glass_look(&dir), [10, 80, 150, 0]);
        userdata::set(&dir, GLASS_LOOK_KEY, "broken").unwrap();
        assert_eq!(glass_look(&dir), DEFAULT_GLASS_LOOK);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn full_performance_leaves_the_saved_looks_alone() {
        let dir = std::env::temp_dir().join(format!("nebula-prefs-fast-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (key, value) in [
            ("theme", "rose"),
            ("glass", "on"),
            ("cursor", "ring"),
            ("home-color", "teal"),
            ("home-logo", "on"),
            (HOME_PICTURE_KEY, "data:image/webp;base64,UklGRg=="),
            ("dock", "on"),
        ] {
            userdata::set(&dir, key, value).unwrap();
        }
        let before = page_settings(&dir, true);
        set_switch(&dir, PERFORMANCE_KEY, true).unwrap();
        assert!(performance(&dir) && !dock::is_wanted(&dir) && dock::saved(&dir));
        set_switch(&dir, PERFORMANCE_KEY, false).unwrap();
        assert!(dock::is_wanted(&dir));
        assert_eq!(page_settings(&dir, true), before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_home_picture_is_checked_saved_and_removed() {
        let dir = std::env::temp_dir().join(format!("nebula-prefs-home-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let picture = "data:image/webp;base64,UklGRg==";
        save_home_picture(&dir, picture).unwrap();
        assert_eq!(home_picture(&dir).as_deref(), Some(picture));
        userdata::set(&dir, HOME_PICTURE_KEY, "https://example.com/a.png").unwrap();
        assert_eq!(home_picture(&dir), None);
        save_home_picture(&dir, "").unwrap();
        assert_eq!(userdata::get(&dir, HOME_PICTURE_KEY), None);
        assert!(!is_home_picture(&format!(
            "data:image/webp;base64,{}",
            "A".repeat(MAX_HOME_PICTURE_BYTES)
        )));
        let _ = std::fs::remove_dir_all(&dir);
    }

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

    #[test]
    fn damaged_saved_values_fall_back_to_the_defaults() {
        let dir = std::env::temp_dir().join(format!("nebula-prefs-bad-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (key, value) in [
            (ZOOM_KEY, "5000"),
            (ON_TOP_KEY, "ON"),
            (CLOSE_TO_TRAY_KEY, "yes"),
            (BADGE_KEY, "nope"),
            (CLOCK_HOURS_KEY, "13"),
            (TEMP_UNIT_KEY, "K"),
        ] {
            userdata::set(&dir, key, value).unwrap();
        }
        assert_eq!(zoom(&dir), 100);
        assert!(!on_top(&dir) && !close_to_tray(&dir) && badge(&dir));
        assert_eq!(units_json(&dir), json!({ "hours": "auto", "temp": "c" }));
        for (text, percent) in [("50", 50), ("200", 200), ("49", 100), ("201", 100)] {
            userdata::set(&dir, ZOOM_KEY, text).unwrap();
            assert_eq!(zoom(&dir), percent, "{text}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
