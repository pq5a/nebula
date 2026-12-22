//! The liquid-glass look, on or off. It is saved as "on" or "off" and is off unless
//! the file says "on", so a missing or damaged file keeps the classic look.
//! The page (src/chrome.js) draws the glass; Rust only keeps the choice.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

const GLASS_FILE: &str = "glass.txt";

fn glass_path(data_dir: &Path) -> PathBuf {
    data_dir.join(GLASS_FILE)
}

pub fn parse_glass(text: &str) -> bool {
    text.trim() == "on"
}

pub fn saved(data_dir: &Path) -> bool {
    fs::read_to_string(glass_path(data_dir)).map_or(false, |s| parse_glass(&s))
}

pub fn save(data_dir: &Path, on: bool) -> io::Result<()> {
    fs::write(glass_path(data_dir), if on { "on" } else { "off" })
}

#[cfg(test)]
mod tests {
    use super::parse_glass;

    #[test]
    fn glass_is_off_unless_turned_on() {
        assert!(parse_glass("on\n"));
        assert!(!parse_glass(""));
        assert!(!parse_glass("garbage"));
        assert!(!parse_glass("off"));
    }
}
