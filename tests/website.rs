//! The website's security policy names its scripts by their hash. With a wrong one, browsers do not
//! run the script.

use sha2::{Digest, Sha256};

const PAGE: &str = include_str!("../index.html");

fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::new();
    for chunk in bytes.chunks(3) {
        let bits = (0..3).fold(0, |bits, i| {
            bits << 8 | u32::from(*chunk.get(i).unwrap_or(&0))
        });
        for i in 0..4 {
            let letter = LETTERS[(bits >> (18 - 6 * i)) as usize & 63];
            text.push(if i > chunk.len() { '=' } else { letter.into() });
        }
    }
    text
}

#[test]
fn the_policy_allows_both_scripts() {
    // Browsers hash a script with plain line ends, whatever the file has.
    let page = PAGE.replace("\r\n", "\n");
    let (_, rest) = page.split_once("script-src ").unwrap();
    let (allowed, _) = rest.split_once(';').unwrap();
    let wanted: Vec<String> = page
        .split("<script>")
        .skip(1)
        .map(|rest| rest.split_once("</script>").unwrap().0)
        .map(|script| format!("'sha256-{}'", base64(&Sha256::digest(script))))
        .collect();
    assert_eq!(wanted.len(), 2);
    assert_eq!(allowed, wanted.join(" "), "put the right one in index.html");
}
