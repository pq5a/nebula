//! Saved appearance and behaviour settings, and how they are handed to the pages.

use std::{io, path::Path};

use serde_json::{json, Value};

use crate::{background, dock, flavor, lock, places, region, startup, themes, userdata};

pub const CURSOR_KEY: &str = "cursor";
pub const GLASS_KEY: &str = "glass";
pub const WALL_SIDES_KEY: &str = "wall-sides";
pub const THROTTLE_KEY: &str = "throttle";
pub const HOME_COLOR_KEY: &str = "home-color";
pub const HOME_LOGO_KEY: &str = "home-logo";
/// There only while Vencord is switched off.
pub const NO_VENCORD_KEY: &str = "no-vencord";
pub const ZOOM_KEY: &str = "zoom";
pub const ON_TOP_KEY: &str = "on-top";
pub const CLOSE_TO_TRAY_KEY: &str = "close-to-tray";
pub const BADGE_KEY: &str = "badge";
pub const CLOCK_HOURS_KEY: &str = "clock-hours";
pub const TEMP_UNIT_KEY: &str = "temp-unit";
pub const PERFORMANCE_KEY: &str = "performance";
pub const GLASS_LOOK_KEY: &str = "glass-look";
pub const FONT_KEY: &str = "font";

/// Percent.
const DEFAULT_ZOOM: u32 = 100;
const ZOOM_RANGE: std::ops::RangeInclusive<u32> = 50..=200;
/// Blur in pixels, then opacity, colour and shine in percent. `GLASS_SLIDERS` in chrome.js has the same.
const DEFAULT_GLASS_LOOK: [u32; 4] = [24, 50, 100, 100];
const MAX_GLASS_LOOK: [u32; 4] = [60, 100, 200, 200];
/// "auto" follows Windows.
const CLOCK_HOURS: [&str; 3] = ["auto", "12", "24"];
const TEMP_UNITS: [&str; 2] = ["c", "f"];

/// "own" is the user's own picture, which is saved apart.
const CURSORS: [&str; 6] = ["system", "cross", "dot", "ring", "corners", OWN_CURSOR];
const OWN_CURSOR: &str = "own";

/// The user's own pointer: where it points, in pixels from the top left, and the small data URL
/// the page made, like `0,0;data:image/webp;base64,AA==`.
pub const CURSOR_PICTURE_KEY: &str = "cursor-picture";
const MAX_CURSOR_PICTURE_BYTES: usize = 32 * 1024;
/// Pixels. `CURSOR_SIDE` in chrome.js and setup.html has the same.
const CURSOR_SIDE: u32 = 32;

/// Starts the setting when it names one of this PC's fonts, like `own:Papyrus`.
const OWN_FONT_PREFIX: &str = "own:";
const MAX_FONT_NAME_CHARS: usize = 64;

/// "default" leaves Discord's own fonts. `FONTS` in chrome.js has the same, and so does dock.html.
const FONTS: [&str; 10] = [
    "default",
    "sans",
    "serif",
    "mono",
    "classic",
    "humanist",
    "wide",
    "narrow",
    "comic",
    "handwritten",
];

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

pub fn known_font(id: &str) -> Option<&'static str> {
    find_known(&FONTS, id)
}

/// Whether this can name a font inside a page's styles.
pub fn is_font_name(name: &str) -> bool {
    !name.is_empty()
        && name.trim() == name
        && name.chars().count() <= MAX_FONT_NAME_CHARS
        // Names with an @ are the sideways versions of other fonts.
        && !name.starts_with('@')
        && !name
            .chars()
            .any(|c| c.is_control() || matches!(c, '"' | '\\' | '<' | '>' | '{' | '}' | ';'))
}

/// Whether this is one of Nebula's fonts, or one the user picked from this PC.
pub fn is_font(value: &str) -> bool {
    known_font(value).is_some()
        || value
            .strip_prefix(OWN_FONT_PREFIX)
            .is_some_and(is_font_name)
}

pub fn is_cursor_picture(value: &str) -> bool {
    let Some((point, picture)) = value.split_once(';') else {
        return false;
    };
    let is_inside = |text: &str| matches!(text.parse::<u32>(), Ok(n) if n < CURSOR_SIDE && n.to_string() == text);
    point
        .split_once(',')
        .is_some_and(|(x, y)| is_inside(x) && is_inside(y))
        && background::is_image_within(picture, MAX_CURSOR_PICTURE_BYTES)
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

/// On unless explicitly turned off.
fn is_not_off(data_dir: &Path, key: &str) -> bool {
    userdata::get(data_dir, key).is_none_or(|value| value != "off")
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

pub fn badge(data_dir: &Path) -> bool {
    is_not_off(data_dir, BADGE_KEY)
}

pub fn cursor(data_dir: &Path) -> &'static str {
    userdata::get(data_dir, CURSOR_KEY)
        .and_then(|id| known_cursor(&id))
        .filter(|id| *id != OWN_CURSOR || cursor_picture(data_dir).is_some())
        .unwrap_or(CURSORS[0])
}

pub fn cursor_picture(data_dir: &Path) -> Option<String> {
    userdata::get(data_dir, CURSOR_PICTURE_KEY).filter(|picture| is_cursor_picture(picture))
}

/// Saves the user's own pointer and switches to it. An empty `picture` removes it.
pub fn save_cursor_picture(data_dir: &Path, picture: &str) -> io::Result<()> {
    if !picture.is_empty() {
        userdata::set_later(data_dir, CURSOR_PICTURE_KEY, picture)?;
        return userdata::set_later(data_dir, CURSOR_KEY, OWN_CURSOR);
    }
    if userdata::get(data_dir, CURSOR_KEY).is_some_and(|id| id == OWN_CURSOR) {
        userdata::set_later(data_dir, CURSOR_KEY, CURSORS[0])?;
    }
    userdata::remove_later(data_dir, CURSOR_PICTURE_KEY)
}

pub fn font(data_dir: &Path) -> String {
    userdata::get(data_dir, FONT_KEY)
        .filter(|value| is_font(value))
        .unwrap_or_else(|| FONTS[0].to_owned())
}

/// Whether the home button shows Nebula's logo instead of Discord's.
fn home_logo(data_dir: &Path) -> bool {
    is_on(data_dir, HOME_LOGO_KEY)
}

fn home_picture(data_dir: &Path) -> Option<String> {
    userdata::get(data_dir, HOME_PICTURE_KEY).filter(|picture| is_home_picture(picture))
}

/// An empty `picture` goes back to the logo.
pub fn save_home_picture(data_dir: &Path, picture: &str) -> io::Result<()> {
    if picture.is_empty() {
        userdata::remove_later(data_dir, HOME_PICTURE_KEY)
    } else {
        userdata::set_later(data_dir, HOME_PICTURE_KEY, picture)
    }
}

fn home_color(data_dir: &Path) -> &'static str {
    userdata::get(data_dir, HOME_COLOR_KEY)
        .and_then(|id| known_home_color(&id))
        .unwrap_or(HOME_COLORS[0])
}

pub fn throttle(data_dir: &Path) -> bool {
    is_not_off(data_dir, THROTTLE_KEY)
}

pub fn glass(data_dir: &Path) -> bool {
    is_on(data_dir, GLASS_KEY)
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
    userdata::set_later(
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
    is_on(data_dir, WALL_SIDES_KEY)
}

pub fn vencord(data_dir: &Path) -> bool {
    userdata::get(data_dir, NO_VENCORD_KEY).is_none_or(|value| value != "yes")
}

pub fn set_switch(data_dir: &Path, key: &str, is_on: bool) -> io::Result<()> {
    userdata::set_later(data_dir, key, if is_on { "on" } else { "off" })
}

/// Everything the Discord page needs to draw itself. Scripts of others run there too, so it gets
/// the names of the chosen places without where they are.
pub fn page_settings(data_dir: &Path, dock_on: bool) -> Value {
    userdata::read_once(data_dir, || {
        let custom = themes::saved_custom(data_dir)
            .map(|colors| json!({ "bg": colors.bg, "accent": colors.accent }));
        let named = |place: places::Place| json!({ "name": place.name, "region": place.region, "country": place.country });
        // The menu also writes the time there.
        let clock_place = places::saved(data_dir, places::CLOCK_KEY).map(|place| {
            let timezone = place.timezone.clone();
            let mut named = named(place);
            named["timezone"] = timezone.into();
            named
        });
        json!({
            "theme": themes::saved_theme(data_dir),
            "custom": custom,
            "performance": performance(data_dir),
            "throttle": throttle(data_dir),
            "cursor": cursor(data_dir),
            "cursorPicture": cursor_picture(data_dir),
            "font": font(data_dir),
            "glass": glass(data_dir),
            "glassLook": glass_look(data_dir),
            "wallSides": wall_sides(data_dir),
            "home": home_color(data_dir),
            "homeLogo": home_logo(data_dir),
            "homePicture": home_picture(data_dir),
            "dock": dock_on,
            "dockSide": dock::side(data_dir).id(),
            "hiddenWidgets": dock::hidden(data_dir),
            "blur": background::blur(data_dir),
            "weatherPlace": places::saved(data_dir, places::WEATHER_KEY).map(named),
            "clockPlace": clock_place,
            "zoom": zoom(data_dir),
            "onTop": on_top(data_dir),
            "closeToTray": close_to_tray(data_dir),
            "startup": startup::is_enabled(),
            "badge": badge(data_dir),
            "clockHours": clock_hours(data_dir),
            "tempUnit": temp_unit(data_dir),
            "region": region::json(),
            "hasPin": lock::is_set(data_dir),
            "version": env!("CARGO_PKG_VERSION"),
            "canUpdate": flavor::CHECKS_FOR_UPDATES,
        })
    })
}

/// The same for Nebula's own setup page, which hands the places back whole.
pub fn setup_settings(data_dir: &Path, dock_on: bool) -> Value {
    let mut settings = page_settings(data_dir, dock_on);
    for (name, key) in [
        ("weatherPlace", places::WEATHER_KEY),
        ("clockPlace", places::CLOCK_KEY),
    ] {
        settings[name] = json!(places::saved(data_dir, key).map(|place| place.to_json()));
    }
    settings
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
        let dir = userdata::Scratch::new("prefs");
        let settings = page_settings(&dir, false);
        for (key, value) in [
            ("zoom", json!(100)),
            ("onTop", json!(false)),
            ("closeToTray", json!(false)),
            ("performance", json!(false)),
            ("badge", json!(true)),
            ("clockHours", json!("auto")),
            ("tempUnit", json!("c")),
            ("font", json!("default")),
            ("cursorPicture", json!(null)),
            ("dockSide", json!("right")),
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
    fn the_page_is_not_told_where_a_place_is() {
        let dir = userdata::Scratch::new("prefs-places");
        let leeds = places::Place::parse(
            r#"{"name":"Leeds","region":"England","country":"United Kingdom","latitude":53.8,"longitude":-1.55,"timezone":"Europe/London"}"#,
        );
        for key in [places::WEATHER_KEY, places::CLOCK_KEY] {
            places::save(&dir, key, leeds.as_ref()).unwrap();
        }
        let settings = page_settings(&dir, false);
        assert_eq!(
            settings["weatherPlace"],
            json!({ "name": "Leeds", "region": "England", "country": "United Kingdom" })
        );
        assert_eq!(settings["clockPlace"]["timezone"], "Europe/London");
        assert!(!settings.to_string().contains("latitude"));
        let whole = leeds.unwrap().to_json();
        assert_eq!(setup_settings(&dir, false)["weatherPlace"], whole);
        assert_eq!(setup_settings(&dir, false)["clockPlace"], whole);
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

        let dir = userdata::Scratch::new("prefs-glass");
        save_glass_look(&dir, [10, 80, 150, 0]).unwrap();
        assert_eq!(glass_look(&dir), [10, 80, 150, 0]);
        userdata::set(&dir, GLASS_LOOK_KEY, "broken").unwrap();
        assert_eq!(glass_look(&dir), DEFAULT_GLASS_LOOK);
    }

    #[test]
    fn full_performance_leaves_the_saved_looks_alone() {
        let dir = userdata::Scratch::new("prefs-fast");
        for (key, value) in [
            ("theme", "rose"),
            ("glass", "on"),
            ("cursor", "ring"),
            (FONT_KEY, "serif"),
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
    }

    #[test]
    fn a_home_picture_is_checked_saved_and_removed() {
        let dir = userdata::Scratch::new("prefs-home");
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
    fn an_own_cursor_is_checked_saved_and_removed() {
        let dir = userdata::Scratch::new("prefs-cursor");
        userdata::set(&dir, "cursor", "own").unwrap();
        assert_eq!(cursor(&dir), "system");
        let picture = "3,31;data:image/webp;base64,UklGRg==";
        save_cursor_picture(&dir, picture).unwrap();
        assert_eq!(cursor(&dir), "own");
        assert_eq!(cursor_picture(&dir).as_deref(), Some(picture));
        save_cursor_picture(&dir, "").unwrap();
        assert_eq!((cursor(&dir), cursor_picture(&dir)), ("system", None));

        // Removing a picture that is not in use leaves the pointer that is.
        save_cursor_picture(&dir, picture).unwrap();
        userdata::set(&dir, "cursor", "ring").unwrap();
        save_cursor_picture(&dir, "").unwrap();
        assert_eq!(cursor(&dir), "ring");

        for text in [
            "data:image/webp;base64,UklGRg==",
            "32,0;data:image/webp;base64,UklGRg==",
            "-1,0;data:image/webp;base64,UklGRg==",
            "+1,0;data:image/webp;base64,UklGRg==",
            "0;data:image/webp;base64,UklGRg==",
            "0,0;https://example.com/a.png",
            "0,0;",
            "",
        ] {
            assert!(!is_cursor_picture(text), "{text}");
        }
    }

    #[test]
    fn any_font_of_this_pc_can_be_named() {
        for name in [
            "own:Papyrus",
            "own:Segoe UI Semibold",
            "own:O'Reilly Sans",
            "own:游ゴシック",
            "serif",
        ] {
            assert!(is_font(name), "{name}");
        }
        let long = format!("own:{}", "a".repeat(MAX_FONT_NAME_CHARS + 1));
        for name in [
            "own:",
            "own: Papyrus",
            "own:@Batang",
            "own:a\"; } body { display: none",
            "own:a\\",
            "own:</style>",
            "Papyrus",
            &long,
        ] {
            assert!(!is_font(name), "{name}");
        }
    }

    #[test]
    fn only_known_fonts_are_accepted() {
        assert_eq!(known_font("serif"), Some("serif"));
        assert_eq!(known_font("mono\n"), Some("mono"));
        assert_eq!(known_font("Comic Sans MS"), None);
        assert_eq!(known_font("serif;} body{display:none"), None);

        let script = include_str!("chrome.js");
        let list = script.split("var FONTS = [").nth(1).unwrap();
        let list = list.split("\n  ];").next().unwrap();
        let in_page: Vec<&str> = list
            .split("{ id: \"")
            .skip(1)
            .map(|entry| entry.split('"').next().unwrap())
            .collect();
        assert_eq!(in_page, FONTS);

        // The files may differ in how their lines end.
        let setup = include_str!("setup.html").replace('\r', "");
        let list = list.replace('\r', "");
        assert!(setup.contains(&format!("var FONTS = [{list}\n  ];")));

        // The widgets use the same fonts as Discord.
        let dock = include_str!("dock.html");
        for entry in list.split("{ id: \"").skip(2) {
            let id = entry.split('"').next().unwrap();
            let family = entry.split("family: \"").nth(1).unwrap();
            let family = family.split('"').next().unwrap();
            assert!(dock.contains(&format!("{id}: \"{family}\"")), "{id}");
        }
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
        let dir = userdata::Scratch::new("prefs-bad");
        for (key, value) in [
            (ZOOM_KEY, "5000"),
            (ON_TOP_KEY, "ON"),
            (CLOSE_TO_TRAY_KEY, "yes"),
            (BADGE_KEY, "nope"),
            (CLOCK_HOURS_KEY, "13"),
            (TEMP_UNIT_KEY, "K"),
            (FONT_KEY, "papyrus"),
        ] {
            userdata::set(&dir, key, value).unwrap();
        }
        assert_eq!(zoom(&dir), 100);
        assert!(!on_top(&dir) && !close_to_tray(&dir) && badge(&dir));
        assert_eq!(font(&dir), "default");
        assert_eq!(units_json(&dir), json!({ "hours": "auto", "temp": "c" }));
        for (text, percent) in [("50", 50), ("200", 200), ("49", 100), ("201", 100)] {
            userdata::set(&dir, ZOOM_KEY, text).unwrap();
            assert_eq!(zoom(&dir), percent, "{text}");
        }
    }
}
