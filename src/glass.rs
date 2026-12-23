
use std::{io, path::Path};

use crate::userdata;

pub fn parse_glass(text: &str) -> bool {
    text.trim() == "on"
}

pub fn saved(data_dir: &Path) -> bool {
    userdata::get(data_dir, "glass").map_or(false, |s| parse_glass(&s))
}

pub fn save(data_dir: &Path, on: bool) -> io::Result<()> {
    userdata::set(data_dir, "glass", if on { "on" } else { "off" })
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
