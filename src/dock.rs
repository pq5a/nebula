use std::{
    io,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::Duration,
};

use serde_json::{json, Value};
use tao::event_loop::EventLoopProxy;

use crate::userdata;

pub const HTML: &str = include_str!("dock.html");

pub const WIDTH: f64 = 320.0;

const WEATHER_EVERY: Duration = Duration::from_secs(30 * 60);
const LOCATION_URL: &str = "https://ipapi.co/json/";
const FORECAST_URL: &str = "https://api.open-meteo.com/v1/forecast";

static WEATHER_STARTED: AtomicBool = AtomicBool::new(false);

pub fn parse(text: &str) -> bool {
    text.trim() == "on"
}

pub fn saved(data_dir: &Path) -> bool {
    userdata::get(data_dir, "dock").is_some_and(|s| parse(&s))
}

pub fn save(data_dir: &Path, on: bool) -> io::Result<()> {
    userdata::set(data_dir, "dock", if on { "on" } else { "off" })
}

pub const CARDS: [&str; 3] = ["time", "weather", "discord"];

pub fn parse_order(text: &str) -> Option<Vec<&'static str>> {
    let mut order: Vec<&'static str> = Vec::new();
    for part in text.trim().split(',') {
        let id = CARDS.iter().copied().find(|card| *card == part)?;
        if order.contains(&id) {
            return None;
        }
        order.push(id);
    }
    (order.len() == CARDS.len()).then_some(order)
}

pub fn saved_order(data_dir: &Path) -> Vec<&'static str> {
    userdata::get(data_dir, "dock-order")
        .and_then(|s| parse_order(&s))
        .unwrap_or_else(|| CARDS.to_vec())
}

pub fn save_order(data_dir: &Path, order: &[&str]) -> io::Result<()> {
    userdata::set(data_dir, "dock-order", &order.join(","))
}

pub fn clean_profile(text: &str) -> Option<String> {
    let value: Value = serde_json::from_str(text).ok()?;
    let object = value.as_object()?;
    let name = object.get("name")?.as_str()?;
    if name.trim().is_empty() || name.chars().count() > 200 {
        return None;
    }
    Some(value.to_string())
}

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
    let lat = location
        .get("latitude")
        .and_then(Value::as_f64)
        .ok_or("no latitude")?;
    let lon = location
        .get("longitude")
        .and_then(Value::as_f64)
        .ok_or("no longitude")?;
    let city = location
        .get("city")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    let request = agent
        .get(FORECAST_URL)
        .query("latitude", &lat.to_string())
        .query("longitude", &lon.to_string())
        .query("current", "temperature_2m,weather_code")
        .query("temperature_unit", "celsius");
    let forecast = get_json(request, "forecast")?;
    weather_json(&city, &forecast).ok_or_else(|| "forecast had no current weather".to_string())
}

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
        if proxy
            .send_event(format!("internal:weather:{body}"))
            .is_err()
        {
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
    fn card_order_must_name_every_card_once() {
        assert_eq!(
            parse_order("weather,time,discord\n"),
            Some(vec!["weather", "time", "discord"])
        );
        assert_eq!(parse_order("time,time,discord"), None);
        assert_eq!(parse_order("time,weather"), None);
        assert_eq!(parse_order("time,weather,discord,x"), None);
        assert_eq!(parse_order("time,weather,../evil"), None);
        assert_eq!(parse_order(""), None);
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
