//! The count of unread mentions on Nebula's taskbar button.

use crate::APP_NAME;

/// Windows scales it down to the size of the overlay.
pub const SIZE: u32 = 32;
const MAX_SHOWN: u32 = 9;
const COLOR: [u8; 3] = [0xed, 0x42, 0x45];

/// Three pixels a row, the leftmost in the highest bit.
const DIGITS: [[u8; 5]; 10] = [
    [0b111, 0b101, 0b101, 0b101, 0b111],
    [0b010, 0b110, 0b010, 0b010, 0b111],
    [0b111, 0b001, 0b111, 0b100, 0b111],
    [0b111, 0b001, 0b111, 0b001, 0b111],
    [0b101, 0b101, 0b111, 0b001, 0b001],
    [0b111, 0b100, 0b111, 0b001, 0b111],
    [0b111, 0b100, 0b111, 0b101, 0b111],
    [0b111, 0b001, 0b010, 0b010, 0b010],
    [0b111, 0b101, 0b111, 0b101, 0b111],
    [0b111, 0b101, 0b111, 0b001, 0b111],
];
const PLUS: [u8; 5] = [0b000, 0b010, 0b111, 0b010, 0b000];
const GLYPH_WIDTH: u32 = 3;
const GLYPH_HEIGHT: u32 = 5;

/// Discord starts its title with the number of mentions, like `(3) Discord`.
pub fn parse_unread(title: &str) -> u32 {
    title
        .trim_start()
        .strip_prefix('(')
        .and_then(|rest| rest.split_once(')'))
        .map(|(count, _)| count.trim_end_matches('+'))
        .filter(|count| !count.is_empty() && count.bytes().all(|b| b.is_ascii_digit()))
        .map_or(0, |count| count.parse().unwrap_or(u32::MAX))
}

/// What the badge looks like for a count, so it is only drawn again when that changes.
pub fn shown(unread: u32) -> u32 {
    unread.min(MAX_SHOWN + 1)
}

pub fn tooltip(unread: u32) -> String {
    match unread {
        0 => APP_NAME.to_owned(),
        1 => format!("{APP_NAME} (1 mention)"),
        _ => format!("{APP_NAME} ({unread} mentions)"),
    }
}

/// A red circle with the count, or `9+`, as RGBA pixels.
pub fn draw(unread: u32) -> Vec<u8> {
    let mut glyphs = vec![DIGITS[unread.min(MAX_SHOWN) as usize]];
    if unread > MAX_SHOWN {
        glyphs.push(PLUS);
    }
    let scale = if glyphs.len() == 1 { 4 } else { 3 };
    let columns = glyphs.len() as u32 * (GLYPH_WIDTH + 1) - 1;
    let left = (SIZE - columns * scale) / 2;
    let top = (SIZE - GLYPH_HEIGHT * scale) / 2;
    let is_text = |x: u32, y: u32| {
        let (Some(x), Some(y)) = (x.checked_sub(left), y.checked_sub(top)) else {
            return false;
        };
        let (column, row) = (x / scale, y / scale);
        let bit = column % (GLYPH_WIDTH + 1);
        glyphs
            .get((column / (GLYPH_WIDTH + 1)) as usize)
            .and_then(|glyph| glyph.get(row as usize))
            .is_some_and(|line| bit < GLYPH_WIDTH && line >> (GLYPH_WIDTH - 1 - bit) & 1 == 1)
    };

    let radius = SIZE as f32 / 2.0;
    let mut pixels = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let distance = (x as f32 + 0.5 - radius).hypot(y as f32 + 0.5 - radius);
            // The last pixel fades out, so the edge is smooth.
            let alpha = ((radius - distance).clamp(0.0, 1.0) * 255.0) as u8;
            let color = if is_text(x, y) { [255; 3] } else { COLOR };
            pixels.extend(color);
            pixels.push(alpha);
        }
    }
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_leading_count_is_read() {
        assert_eq!(parse_unread("(3) Discord | #general"), 3);
        assert_eq!(parse_unread("(128) Discord"), 128);
        assert_eq!(parse_unread("(99+) Discord"), 99);
        assert_eq!(parse_unread("(99999999999) Discord"), u32::MAX);
        for title in [
            "Discord",
            "• Discord | #general",
            "Discord | #room (3)",
            "() Discord",
            "(-1) Discord",
            "(new) Discord",
            "(3",
            "",
        ] {
            assert_eq!(parse_unread(title), 0, "{title}");
        }
    }

    #[test]
    fn counts_above_nine_look_the_same() {
        assert_eq!(shown(0), 0);
        assert_eq!(shown(9), 9);
        assert_eq!(shown(10), shown(4000));
        assert_ne!(draw(9), draw(10));
        assert_eq!(draw(10), draw(4000));
    }

    #[test]
    fn the_whole_count_fits_in_the_circle() {
        let white = |unread: u32| {
            draw(unread)
                .chunks(4)
                .filter(|pixel| pixel[..3] == [255; 3])
                .map(|pixel| pixel[3])
                .collect::<Vec<u8>>()
        };
        for unread in 1..=10 {
            let text = white(unread);
            assert!(!text.is_empty() && text.iter().all(|alpha| *alpha == 255));
        }
        assert_eq!(draw(1).len(), (SIZE * SIZE * 4) as usize);
        assert_eq!(draw(1)[3], 0, "the corners are clear");
    }

    #[test]
    fn the_tooltip_names_the_count() {
        assert_eq!(tooltip(0), "Nebula");
        assert_eq!(tooltip(1), "Nebula (1 mention)");
        assert_eq!(tooltip(12), "Nebula (12 mentions)");
    }

    #[test]
    fn odd_counts_in_a_title_are_read_safely() {
        assert_eq!(parse_unread("  (7) Discord"), 7);
        assert_eq!(parse_unread("(007) Discord"), 7);
        assert_eq!(parse_unread("(0) Discord"), 0);
        assert_eq!(parse_unread("(4294967295) Discord"), u32::MAX);
        for title in [
            "(+) Discord",
            "( 3) Discord",
            "(3 ) Discord",
            "(1,000) Discord",
            "(\u{ff13}) Discord",
            "((3)) Discord",
            "[3] Discord",
        ] {
            assert_eq!(parse_unread(title), 0, "{title}");
        }
        assert_eq!(shown(u32::MAX), shown(10));
    }
}
