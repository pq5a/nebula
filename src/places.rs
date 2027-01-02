//! Places the user can pick for the dock's weather and clock.

use std::path::Path;

use serde_json::{json, Value};

use crate::{updater, userdata};

/// Settings keys. A missing key means "automatic".
pub const WEATHER_KEY: &str = "weather-place";
pub const CLOCK_KEY: &str = "clock-place";

const SEARCH_URL: &str = "https://geocoding-api.open-meteo.com/v1/search";
const MAX_RESULTS: &str = "6";
const MAX_QUERY_CHARS: usize = 80;
const MAX_TEXT_CHARS: usize = 120;

#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub name: String,
    pub region: String,
    pub country: String,
    pub latitude: f64,
    pub longitude: f64,
    pub timezone: String,
}

fn is_timezone(text: &str) -> bool {
    (1..=64).contains(&text.len())
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'_' | b'-' | b'+'))
}

impl Place {
    fn from_value(value: &Value, region_key: &str) -> Option<Self> {
        let text = |key: &str| -> String {
            let text = value.get(key).and_then(Value::as_str).unwrap_or("");
            text.trim().chars().take(MAX_TEXT_CHARS).collect()
        };
        let degrees = |key: &str, limit: f64| {
            let number = value.get(key)?.as_f64()?;
            (number.abs() <= limit).then_some(number)
        };
        let place = Self {
            name: text("name"),
            region: text(region_key),
            country: text("country"),
            latitude: degrees("latitude", 90.0)?,
            longitude: degrees("longitude", 180.0)?,
            timezone: text("timezone"),
        };
        (!place.name.is_empty() && is_timezone(&place.timezone)).then_some(place)
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::from_value(&serde_json::from_str(text).ok()?, "region")
    }

    pub fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "region": self.region,
            "country": self.country,
            "latitude": self.latitude,
            "longitude": self.longitude,
            "timezone": self.timezone,
        })
    }
}

pub fn saved(data_dir: &Path, key: &str) -> Option<Place> {
    Place::parse(&userdata::get(data_dir, key)?)
}

pub fn save(data_dir: &Path, key: &str, place: Option<&Place>) -> std::io::Result<()> {
    match place {
        Some(place) => userdata::set_later(data_dir, key, &place.to_json().to_string()),
        None => userdata::remove_later(data_dir, key),
    }
}

fn read_results(reply: &Value) -> Vec<Value> {
    reply
        .get("results")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|result| Place::from_value(result, "admin1"))
        .map(|place| place.to_json())
        .collect()
}

fn search(query: &str) -> Result<Vec<Value>, String> {
    let text = updater::agent()?
        .get(SEARCH_URL)
        .query("name", query)
        .query("count", MAX_RESULTS)
        .query("format", "json")
        .call()
        .map_err(|e| format!("place search failed: {e}"))?
        .into_string()
        .map_err(|e| format!("place search: could not read reply: {e}"))?;
    let reply = serde_json::from_str(&text).map_err(|e| format!("place search: bad reply: {e}"))?;
    Ok(read_results(&reply))
}

/// Runs a `{"id":1,"query":"Leeds"}` request and returns the JSON answer for the page.
pub fn answer(request: &str) -> Option<String> {
    let request: Value = serde_json::from_str(request).ok()?;
    let id = request.get("id")?.as_u64()?;
    let query: String = request.get("query")?.as_str()?.trim().to_owned();
    if query.is_empty() || query.chars().count() > MAX_QUERY_CHARS {
        return None;
    }
    let reply = match search(&query) {
        Ok(places) => json!({ "id": id, "places": places }),
        Err(e) => {
            eprintln!("{e}");
            json!({ "id": id, "error": "Search is unavailable. Check your connection." })
        }
    };
    Some(reply.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEEDS: &str = r#"{"name":"Leeds","region":"England","country":"United Kingdom","latitude":53.8,"longitude":-1.55,"timezone":"Europe/London"}"#;

    #[test]
    fn places_round_trip() {
        let place = Place::parse(LEEDS).unwrap();
        assert_eq!(Place::parse(&place.to_json().to_string()), Some(place));
    }

    #[test]
    fn bad_places_are_rejected() {
        assert_eq!(Place::parse("auto"), None);
        assert_eq!(Place::parse(&LEEDS.replace("53.8", "153.8")), None);
        assert_eq!(
            Place::parse(&LEEDS.replace("Europe/London", "x\\\");")),
            None
        );
        assert_eq!(Place::parse(&LEEDS.replace("\"Leeds\"", "\" \"")), None);
    }

    #[test]
    fn search_results_use_the_first_admin_level_as_region() {
        let reply = json!({ "results": [
            { "name": "Leeds", "admin1": "England", "country": "United Kingdom",
              "latitude": 53.8, "longitude": -1.5, "timezone": "Europe/London" },
            { "name": "No timezone", "latitude": 1.0, "longitude": 1.0 }
        ] });
        let places = read_results(&reply);
        assert_eq!(places.len(), 1);
        assert_eq!(places[0]["region"], "England");
        assert!(read_results(&json!({})).is_empty());
    }
}
