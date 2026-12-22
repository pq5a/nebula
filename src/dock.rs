// The right-side dock: a clock, the weather and the signed-in user's Discord card.
// It is a separate webview (src/dock.html) beside the Discord panes. Rust owns the
// data: the profile comes from Discord's user panel (src/chrome.js) and the weather
// is fetched here, so the dock page needs no network access of its own.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::Duration,
};

use serde_json::{json, Value};
use tao::event_loop::EventLoopProxy;

pub const HTML: &str = include_str!("dock.html");

// Width of the dock in logical pixels. The Discord panes get the rest of the window.
pub const WIDTH: f64 = 320.0;

// Weather is refreshed this often while the dock is open.
const WEATHER_EVERY: Duration = Duration::from_secs(30 * 60);
const LOCATION_URL: &str = "https://ipapi.co/json/";
const FORECAST_URL: &str = "https://api.open-meteo.com/v1/forecast";

// Set once the weather thread is running, so turning the dock on again does not start a second one.
static WEATHER_STARTED: AtomicBool = AtomicBool::new(false);

// The dock is off unless the file says "on", so a missing or damaged file keeps it hidden.
pub fn path(data_dir: &Path) -> PathBuf {
    data_dir.join("dock.txt")
}

pub fn parse(text: &str) -> bool {
    text.trim() == "on"
}

pub fn saved(data_dir: &Path) -> bool {
    fs::read_to_string(path(data_dir)).map_or(false, |s| parse(&s))
}

// Checks a profile sent by the page and returns it as clean JSON for the dock.
// Only an object with a name is kept; anything else is ignored.
pub fn clean_profile(text: &str) -> Option<String> {
    let value: Value = serde_json::from_str(text).ok()?;
    let object = value.as_object()?;
    let name = object.get("name")?.as_str()?;
    if name.trim().is_empty() || name.len() > 200 {
        return None;
    }
    Some(value.to_string())
}

// Text for a WMO weather code (the codes Open-Meteo returns).
fn condition(code: u64) -> (&'static str, &'static str) {
    match code {
        0 => ("Clear", "☀️"),
        1 | 2 => ("Partly cloudy", "⛅"),
        3 => ("Overcast", "☁️"),
        45 | 48 => ("Fog", "🌫️"),
        51..=57 => ("Drizzle", "🌦️"),
        61..=67 | 80..=82 => ("Rain", "🌧️"),
        71..=77 | 85 | 86 => ("Snow", "🌨️"),
        95..=99 => ("Thunderstorm", "⛈️"),
        _ => ("Unknown", "🌡️"),
    }
}

// Reads the forecast response into the JSON the dock shows. Returns None if a field is missing.
pub fn weather_json(city: &str, forecast: &Value) -> Option<String> {
    let current = forecast.get("current")?;
    let temp = current.get("temperature_2m")?.as_f64()?;
    let code = current.get("weather_code")?.as_u64()?;
    let (text, icon) = condition(code);
    Some(
        json!({
            "city": city,
            "temp": temp.round() as i64,
            "unit": "°C",
            "condition": text,
            "icon": icon,
        })
        .to_string(),
    )
}

// Sends a request and parses the reply as JSON.
fn get_json(request: ureq::Request, what: &str) -> Result<Value, String> {
    let text = request
        .call()
        .map_err(|e| format!("{what} failed: {e}"))?
        .into_string()
        .map_err(|e| format!("{what}: could not read reply: {e}"))?;
    serde_json::from_str(&text).map_err(|e| format!("{what}: bad reply: {e}"))
}

fn fetch_weather() -> Result<String, String> {
    let agent = crate::updater::agent()?;
    let location = get_json(agent.get(LOCATION_URL), "location lookup")?;
    let lat = location.get("latitude").and_then(Value::as_f64).ok_or("no latitude")?;
    let lon = location.get("longitude").and_then(Value::as_f64).ok_or("no longitude")?;
    let city = location.get("city").and_then(Value::as_str).unwrap_or("").to_string();

    let request = agent
        .get(FORECAST_URL)
        .query("latitude", &lat.to_string())
        .query("longitude", &lon.to_string())
        .query("current", "temperature_2m,weather_code")
        .query("temperature_unit", "celsius");
    let forecast = get_json(request, "forecast")?;
    weather_json(&city, &forecast).ok_or_else(|| "forecast had no current weather".to_string())
}

// Starts the weather refresh thread once. Each reply goes to the event loop as
// "internal:weather:<json>", which the loop passes to the dock. A failed lookup
// is sent as an error so the dock can say so.
pub fn spawn_weather(proxy: EventLoopProxy<String>) {
    if WEATHER_STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    thread::spawn(move || loop {
        let body = match fetch_weather() {
            Ok(json) => json,
            Err(e) => {
                eprintln!("weather: {e}");
                json!({ "error": "Weather unavailable" }).to_string()
            }
        };
        if proxy.send_event(format!("internal:weather:{body}")).is_err() {
            return;
        }
        thread::sleep(WEATHER_EVERY);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dock_is_off_unless_saved_on() {
        assert!(parse("on\n"));
        assert!(!parse("off"));
        assert!(!parse("garbage"));
        assert!(!parse(""));
    }

    #[test]
    fn profile_needs_a_name() {
        let ok = clean_profile(r#"{"name":"kil","avatar":"https://x/y.png"}"#).unwrap();
        assert!(ok.contains("\"name\":\"kil\""));
        assert_eq!(clean_profile(r#"{"name":"  "}"#), None);
        assert_eq!(clean_profile(r#"{"avatar":"x"}"#), None);
        assert_eq!(clean_profile(r#"["kil"]"#), None);
        assert_eq!(clean_profile("not json"), None);
    }

    #[test]
    fn weather_is_read_from_forecast() {
        let forecast = json!({ "current": { "temperature_2m": 7.6, "weather_code": 61 } });
        let text = weather_json("Leeds", &forecast).unwrap();
        let value: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["city"], "Leeds");
        assert_eq!(value["temp"], 8);
        assert_eq!(value["condition"], "Rain");
        assert_eq!(weather_json("", &json!({})), None);
    }

    #[test]
    fn unknown_weather_code_still_has_text() {
        assert_eq!(condition(1234).0, "Unknown");
        assert_eq!(condition(0).0, "Clear");
    }
}
