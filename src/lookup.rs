//! The dock's user lookup: checking what the page found, and downloading profile pictures.
//! The lookup itself runs in the Discord page, as only that is signed in.

use std::{fs, io::Read, path::Path};

use serde_json::{json, Value};

use crate::updater;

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
}

impl Avatar {
    fn new(id: u64, hash: &str) -> Option<Self> {
        let is_hash =
            hash.len() <= 64 && hash.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
        is_hash.then(|| Self {
            id,
            hash: (!hash.is_empty()).then(|| hash.to_owned()),
        })
    }

    /// Reads `id:hash`, where the hash may be empty.
    pub fn parse(text: &str) -> Option<Self> {
        let (id, hash) = text.split_once(':')?;
        Self::new(parse_id(id)?, hash)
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
            None => format!("{CDN}/embed/avatars/{}.png", (id >> 22) % 6),
        }
    }

    pub fn download(&self, file: &Path) -> Result<(), String> {
        let response = updater::agent()?
            .get(&self.url(4096))
            .call()
            .map_err(|_| "The picture could not be downloaded.")?;
        let mut bytes = Vec::new();
        response
            .into_reader()
            .take(MAX_AVATAR_BYTES)
            .read_to_end(&mut bytes)
            .map_err(|_| "The picture could not be downloaded.")?;
        fs::write(file, bytes).map_err(|e| format!("The picture could not be saved: {e}"))
    }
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
    let avatar = Avatar::new(id, &hash)?;
    Some(
        json!({
            "id": id_text,
            "name": name.unwrap_or_else(|| username.clone()),
            "username": username,
            "joined": field("joined"),
            "avatarHash": hash,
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
        let still = Avatar::parse("80351110224678912:8342729096ea3675442027381ff50dfe").unwrap();
        assert_eq!(
            still.url(128),
            "https://cdn.discordapp.com/avatars/80351110224678912/8342729096ea3675442027381ff50dfe.png?size=128"
        );
        let moving = Avatar::parse("80351110224678912:a_12ab").unwrap();
        assert_eq!(moving.file_name(), "80351110224678912.gif");
        let default = Avatar::parse("80351110224678912:").unwrap();
        assert!(default
            .url(128)
            .starts_with("https://cdn.discordapp.com/embed/avatars/"));
        assert_eq!(Avatar::parse("80351110224678912:../../x"), None);
        assert_eq!(Avatar::parse("80351110224678912"), None);
    }

    /// Needs the internet. Run with `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn live_default_picture_downloads() {
        let file = std::env::temp_dir().join(format!("nebula-avatar-{}.png", std::process::id()));
        let avatar = Avatar::parse("80351110224678912:").unwrap();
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
