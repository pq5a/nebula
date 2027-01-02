use std::{io, path::Path};

use serde_json::{json, Value};
use wry::RGBA;

use crate::{prefs, userdata};

const THEMES: [(&str, RGBA); 12] = [
    ("nebula", (0x0d, 0x0a, 0x1f, 255)),
    ("midnight", (0x05, 0x08, 0x0f, 255)),
    ("ember", (0x14, 0x0a, 0x08, 255)),
    ("aurora", (0x07, 0x13, 0x0f, 255)),
    ("rose", (0x17, 0x0a, 0x12, 255)),
    ("forest", (0x09, 0x12, 0x0a, 255)),
    ("solar", (0x15, 0x11, 0x0a, 255)),
    ("graphite", (0x0b, 0x0c, 0x0f, 255)),
    ("eclipse", (0x00, 0x00, 0x00, 255)),
    ("crimson", (0x12, 0x06, 0x0a, 255)),
    ("orchid", (0x13, 0x07, 0x17, 255)),
    ("mocha", (0x14, 0x10, 0x0d, 255)),
];

const ACCENTS: [(&str, &str); 12] = [
    ("nebula", "#a78bfa"),
    ("midnight", "#38bdf8"),
    ("ember", "#fb923c"),
    ("aurora", "#34d399"),
    ("rose", "#f472b6"),
    ("forest", "#84cc16"),
    ("solar", "#fbbf24"),
    ("graphite", "#94a3b8"),
    ("eclipse", "#e5e5e5"),
    ("crimson", "#ff5c6c"),
    ("orchid", "#e879f9"),
    ("mocha", "#dcb999"),
];

pub const THEME_KEY: &str = "theme";
pub const CUSTOM_KEY: &str = "custom-theme";
const CUSTOM: &str = "custom";
const DEFAULT: &str = "nebula";

#[derive(Clone, Debug, PartialEq)]
pub struct Custom {
    pub bg: String,
    pub accent: String,
}

pub fn known_theme(id: &str) -> Option<&'static str> {
    THEMES.iter().map(|(t, _)| *t).find(|t| *t == id)
}

pub fn saved_theme(data_dir: &Path) -> String {
    let id = userdata::get(data_dir, THEME_KEY).unwrap_or_default();
    if can_select(&id, data_dir) {
        id
    } else {
        DEFAULT.to_owned()
    }
}

pub fn can_select(id: &str, data_dir: &Path) -> bool {
    known_theme(id).is_some() || (id == CUSTOM && saved_custom(data_dir).is_some())
}

pub fn save_theme(data_dir: &Path, id: &str) -> io::Result<()> {
    userdata::set_later(data_dir, THEME_KEY, id)
}

fn normalize_hex(text: &str) -> Option<String> {
    let rest = text.strip_prefix('#')?;
    if rest.len() == 6 && rest.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(format!("#{}", rest.to_ascii_lowercase()))
    } else {
        None
    }
}

pub fn parse_palette(text: &str) -> Option<String> {
    let v: Value = serde_json::from_str(text).ok()?;
    let accent = normalize_hex(v.get("accent")?.as_str()?)?;
    let bg = normalize_hex(v.get("bg")?.as_str()?)?;
    let glass = v.get("glass")?.as_bool()?;
    let look: [u32; 4] = serde_json::from_value(v.get("look")?.clone()).ok()?;
    if !prefs::is_glass_look(&look) {
        return None;
    }
    Some(json!({ "accent": accent, "bg": bg, "glass": glass, "look": look }).to_string())
}

fn hex_to_rgba(hex: &str) -> Option<RGBA> {
    let n = u32::from_str_radix(hex.strip_prefix('#')?, 16).ok()?;
    Some((
        ((n >> 16) & 0xff) as u8,
        ((n >> 8) & 0xff) as u8,
        (n & 0xff) as u8,
        255,
    ))
}

pub fn parse_custom(text: &str) -> Option<Custom> {
    let v: Value = serde_json::from_str(text).ok()?;
    Some(Custom {
        bg: normalize_hex(v.get("bg")?.as_str()?)?,
        accent: normalize_hex(v.get("accent")?.as_str()?)?,
    })
}

pub fn saved_custom(data_dir: &Path) -> Option<Custom> {
    parse_custom(&userdata::get(data_dir, CUSTOM_KEY)?)
}

pub fn save_custom(data_dir: &Path, custom: &Custom) -> io::Result<()> {
    let text = json!({ "bg": custom.bg, "accent": custom.accent }).to_string();
    userdata::set_later(data_dir, CUSTOM_KEY, &text)
}

/// The window's colour under full performance, where Discord wears its own dark theme.
pub const PLAIN_BACKGROUND: RGBA = (0x12, 0x12, 0x14, 255);

const PLAIN_ACCENT: &str = "#5865f2";

/// The background and the accent of what Nebula wears now, as `#rrggbb`.
pub fn colors(data_dir: &Path) -> (String, String) {
    let hex = |(red, green, blue, _): RGBA| format!("#{red:02x}{green:02x}{blue:02x}");
    if prefs::performance(data_dir) {
        return (hex(PLAIN_BACKGROUND), PLAIN_ACCENT.to_owned());
    }
    let theme = saved_theme(data_dir);
    match saved_custom(data_dir) {
        Some(custom) if theme == CUSTOM => (custom.bg, custom.accent),
        _ => {
            let accent = ACCENTS
                .iter()
                .find(|(id, _)| *id == theme)
                .map_or(ACCENTS[0].1, |(_, accent)| *accent);
            (hex(window_background(&theme, None)), accent.to_owned())
        }
    }
}

pub fn window_background(theme: &str, custom: Option<&Custom>) -> RGBA {
    if theme == CUSTOM {
        if let Some(rgba) = custom.and_then(|c| hex_to_rgba(&c.bg)) {
            return rgba;
        }
    }
    THEMES
        .iter()
        .find(|(t, _)| *t == theme)
        .map_or(THEMES[0].1, |(_, color)| *color)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_built_in_themes_are_known() {
        assert_eq!(known_theme("midnight"), Some("midnight"));
        assert_eq!(known_theme("graphite"), Some("graphite"));
        assert_eq!(known_theme("custom"), None);
        assert_eq!(known_theme("../evil"), None);
        assert_eq!(known_theme("nebula\";alert(1)//"), None);
    }

    /// The page draws the themes from its own list, which has to name the same ones.
    #[test]
    fn the_page_has_every_theme_with_the_same_colours() {
        let page = include_str!("chrome.js");
        for (id, (r, g, b, _)) in THEMES {
            let line = page
                .lines()
                .find(|line| line.contains(&format!("{{ id: \"{id}\", name:")))
                .unwrap_or_else(|| panic!("chrome.js has no theme {id}"));
            assert!(
                line.contains(&format!("bg: \"#{r:02x}{g:02x}{b:02x}\"")),
                "{line}"
            );
            let accent = ACCENTS.iter().find(|(name, _)| *name == id).unwrap().1;
            assert!(line.contains(&format!("accent: \"{accent}\"")), "{line}");
        }
    }

    /// Setup has shorter lists of its own, which have to match the page's.
    #[test]
    fn setup_offers_the_same_themes_and_home_colours() {
        let list = |page: &str, name: &str, fields: &[&str]| -> Vec<Vec<Option<String>>> {
            let rest = page.split_once(&format!("var {name} = [")).unwrap().1;
            let list = rest.split_once("];").unwrap().0;
            let field = |entry: &str, field: &str| {
                let value = entry.split_once(&format!("{field}: \""))?.1;
                Some(value.split_once('"')?.0.to_owned())
            };
            list.split('{')
                .skip(1)
                .map(|entry| fields.iter().map(|name| field(entry, name)).collect())
                .collect()
        };
        let (chrome, setup) = (include_str!("chrome.js"), include_str!("setup.html"));
        let themes = |page| list(page, "THEMES", &["id", "name", "bg", "accent"]);
        assert_eq!(themes(chrome).len(), THEMES.len());
        assert_eq!(themes(setup), themes(chrome));

        let names = |page| list(page, "HOME_COLORS", &["id", "name"]);
        assert!(names(chrome).len() > 1);
        assert_eq!(names(setup), names(chrome));
        // The page leaves Discord's own colour out, and setup shows it.
        let colors = |page| list(page, "HOME_COLORS", &["color"]).split_off(1);
        assert_eq!(colors(setup), colors(chrome));
    }

    #[test]
    fn custom_colors_must_be_hex() {
        assert_eq!(
            parse_custom(r##"{"bg":"#0D0A1F","accent":"#a78bfa"}"##),
            Some(Custom {
                bg: "#0d0a1f".into(),
                accent: "#a78bfa".into()
            })
        );
        assert_eq!(parse_custom(r##"{"bg":"#0d0a1f"}"##), None);
        assert_eq!(parse_custom(r##"{"bg":"red","accent":"#a78bfa"}"##), None);
        assert_eq!(
            parse_custom(r##"{"bg":"#0d0a1","accent":"#a78bfa"}"##),
            None
        );
        assert_eq!(
            parse_custom(r##"{"bg":"#0d0a1f\";alert(1)//","accent":"#a78bfa"}"##),
            None
        );
        assert_eq!(parse_custom("not json"), None);
    }

    #[test]
    fn palette_needs_two_hex_colors_and_the_glass_settings() {
        assert_eq!(
            parse_palette(
                r##"{"accent":"#A78BFA","bg":"#0d0a1f","glass":true,"look":[24,50,100,100]}"##
            ),
            Some(
                r##"{"accent":"#a78bfa","bg":"#0d0a1f","glass":true,"look":[24,50,100,100]}"##
                    .to_owned()
            )
        );
        assert_eq!(
            parse_palette(r##"{"accent":"#a78bfa","bg":"#0d0a1f"}"##),
            None
        );
        assert_eq!(
            parse_palette(
                r##"{"accent":"red","bg":"#0d0a1f","glass":false,"look":[24,50,100,100]}"##
            ),
            None
        );
        assert_eq!(
            parse_palette(
                r##"{"accent":"#a78bfa","bg":"#0d0a1f","glass":"yes","look":[24,50,100,100]}"##
            ),
            None
        );
        for look in ["[24,50,100]", "[24,101,100,100]", "[-1,0,0,0]", "\"x\""] {
            let text =
                format!(r##"{{"accent":"#a78bfa","bg":"#0d0a1f","glass":true,"look":{look}}}"##);
            assert_eq!(parse_palette(&text), None, "{look}");
        }
    }

    #[test]
    fn window_background_follows_the_theme() {
        let c = Custom {
            bg: "#102030".into(),
            accent: "#ffffff".into(),
        };
        assert_eq!(
            window_background("custom", Some(&c)),
            (0x10, 0x20, 0x30, 255)
        );
        assert_eq!(window_background("custom", None), THEMES[0].1);
        assert_eq!(window_background("midnight", Some(&c)), THEMES[1].1);
    }
}
