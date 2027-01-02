//! The dock's user lookup: checking what the page found, and downloading profile pictures.
//! The lookup itself runs in the Discord page, as only that is signed in.

use std::{
    ffi::OsString,
    fs,
    io::Read,
    path::{Path, PathBuf},
};

use serde_json::{json, Value};

use crate::{updater, userdata};

const CDN: &str = "https://cdn.discordapp.com";
const MAX_AVATAR_BYTES: u64 = 32 * 1024 * 1024;
const MAX_TEXT_CHARS: usize = 200;

/// Discord IDs are plain numbers of 15 to 20 digits.
pub fn parse_id(text: &str) -> Option<u64> {
    let is_id = (15..=20).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit());
    text.parse().ok().filter(|_| is_id)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Avatar {
    id: u64,
    /// `None` is one of Discord's default pictures.
    hash: Option<String>,
    /// The number after the name that bots still have, or 0.
    discriminator: u64,
}

impl Avatar {
    fn new(id: u64, hash: &str, discriminator: &str) -> Option<Self> {
        let is_hash =
            hash.len() <= 64 && hash.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
        let is_number =
            discriminator.len() <= 4 && discriminator.bytes().all(|b| b.is_ascii_digit());
        (is_hash && is_number).then(|| Self {
            id,
            hash: (!hash.is_empty()).then(|| hash.to_owned()),
            discriminator: discriminator.parse().unwrap_or(0),
        })
    }

    /// Reads `id:hash:discriminator`, where the last two may be empty.
    pub fn parse(text: &str) -> Option<Self> {
        let (id, rest) = text.split_once(':')?;
        let (hash, discriminator) = rest.split_once(':')?;
        Self::new(parse_id(id)?, hash, discriminator)
    }

    pub fn id(&self) -> String {
        self.id.to_string()
    }

    fn is_animated(&self) -> bool {
        self.hash
            .as_ref()
            .is_some_and(|hash| hash.starts_with("a_"))
    }

    pub fn extension(&self) -> &'static str {
        if self.is_animated() {
            "gif"
        } else {
            "png"
        }
    }

    pub fn file_name(&self) -> String {
        format!("{}.{}", self.id, self.extension())
    }

    fn url(&self, size: u32) -> String {
        let (id, extension) = (self.id, self.extension());
        match &self.hash {
            Some(hash) => format!("{CDN}/avatars/{id}/{hash}.{extension}?size={size}"),
            None => {
                let number = match self.discriminator {
                    0 => (id >> 22) % 6,
                    old => old % 5,
                };
                format!("{CDN}/embed/avatars/{number}.png")
            }
        }
    }

    pub fn download(&self, file: &Path) -> Result<(), String> {
        let response = updater::agent()?
            .get(&self.url(4096))
            .call()
            .map_err(|e| failed(&e))?;
        save(file, response.into_reader(), MAX_AVATAR_BYTES)
    }
}

fn failed(error: &dyn std::error::Error) -> String {
    eprintln!("could not download a picture: {error}");
    "The picture could not be downloaded.".into()
}

/// Writes all of a picture, or leaves `file` as it was.
fn save(file: &Path, picture: impl Read, max_bytes: u64) -> Result<(), String> {
    let mut bytes = Vec::new();
    picture
        .take(max_bytes + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| failed(&e))?;
    if bytes.len() as u64 > max_bytes {
        return Err("The picture is too large to download.".into());
    }
    let mut staged = OsString::from(file);
    staged.push(".nebula-tmp");
    let staged = PathBuf::from(staged);
    userdata::replace_file(file, &staged, &bytes).map_err(|e| {
        let _ = fs::remove_file(&staged);
        format!("The picture could not be saved: {e}")
    })
}

/// Checks the page's answer before it is shown in the dock.
pub fn clean_result(text: &str) -> Option<String> {
    let value: Value = serde_json::from_str(text).ok()?;
    let field = |key: &str| -> String {
        let text = value.get(key).and_then(Value::as_str).unwrap_or("");
        text.trim().chars().take(MAX_TEXT_CHARS).collect()
    };
    let id_text = field("id");
    let id = parse_id(&id_text)?;
    let error = field("error");
    if !error.is_empty() {
        return Some(json!({ "id": id_text, "error": error }).to_string());
    }
    let username = field("username");
    if username.is_empty() {
        return None;
    }
    let name = Some(field("name")).filter(|name| !name.is_empty());
    let hash = field("avatar");
    let discriminator = field("discriminator");
    let avatar = Avatar::new(id, &hash, &discriminator)?;
    Some(
        json!({
            "id": id_text,
            "name": name.unwrap_or_else(|| username.clone()),
            "username": username,
            "joined": field("joined"),
            "avatarHash": hash,
            "discriminator": discriminator,
            "avatarUrl": avatar.url(128),
        })
        .to_string(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_plain_numbers() {
        assert_eq!(parse_id("80351110224678912"), Some(80351110224678912));
        for bad in [
            "",
            "123",
            "+8035111022467891",
            "80351110224678912x",
            "999999999999999999999",
        ] {
            assert_eq!(parse_id(bad), None, "{bad}");
        }
    }

    #[test]
    fn avatar_addresses_stay_on_discords_cdn() {
        let still = Avatar::parse("80351110224678912:8342729096ea3675442027381ff50dfe:").unwrap();
        assert_eq!(
            still.url(128),
            "https://cdn.discordapp.com/avatars/80351110224678912/8342729096ea3675442027381ff50dfe.png?size=128"
        );
        let moving = Avatar::parse("80351110224678912:a_12ab:0").unwrap();
        assert_eq!(moving.file_name(), "80351110224678912.gif");
        let default = Avatar::parse("80351110224678912::0").unwrap();
        let number = (80351110224678912u64 >> 22) % 6;
        assert_eq!(
            default.url(128),
            format!("https://cdn.discordapp.com/embed/avatars/{number}.png")
        );
        // Bots still have the number the older rule uses.
        let bot = Avatar::parse("80351110224678912::1337").unwrap();
        assert_eq!(
            bot.url(128),
            "https://cdn.discordapp.com/embed/avatars/2.png"
        );
        assert_eq!(Avatar::parse("80351110224678912:../../x:"), None);
        assert_eq!(Avatar::parse("80351110224678912::12345"), None);
        assert_eq!(Avatar::parse("80351110224678912::-1"), None);
        assert_eq!(Avatar::parse("80351110224678912:abc"), None);
        assert_eq!(Avatar::parse("80351110224678912"), None);
    }

    #[test]
    fn a_picture_is_saved_whole_or_not_at_all() {
        let dir = std::env::temp_dir().join(format!("nebula-lookup-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("1.png");
        save(&file, &b"1234"[..], 4).unwrap();
        assert!(save(&file, &b"12345"[..], 4).is_err());
        assert_eq!(fs::read(&file).unwrap(), b"1234");
        // A folder is in the way, so the write fails.
        fs::create_dir(dir.join("2.png")).unwrap();
        assert!(save(&dir.join("2.png"), &b"1234"[..], 4).is_err());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        fs::remove_dir_all(&dir).unwrap();
    }

    /// Needs the internet. Run with `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn live_default_picture_downloads() {
        let file = std::env::temp_dir().join(format!("nebula-avatar-{}.png", std::process::id()));
        let avatar = Avatar::parse("80351110224678912::").unwrap();
        avatar.download(&file).unwrap();
        assert!(fs::read(&file).unwrap().starts_with(b"\x89PNG"));
        fs::remove_file(file).unwrap();
    }

    #[test]
    fn results_are_checked() {
        let found = clean_result(
            r#"{"id":"80351110224678912","name":"","username":"nelly","avatar":null,"joined":"x","extra":1}"#,
        )
        .unwrap();
        let found: Value = serde_json::from_str(&found).unwrap();
        assert_eq!(found["name"], "nelly");
        assert!(found.get("extra").is_none());
        let failed = clean_result(r#"{"id":"80351110224678912","error":"No"}"#).unwrap();
        assert!(failed.contains("\"error\":\"No\""));
        assert_eq!(clean_result(r#"{"id":"1","username":"x"}"#), None);
        assert_eq!(clean_result(r#"{"id":"80351110224678912"}"#), None);
    }
}
