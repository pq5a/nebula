//! Weather for the right dock. Nothing is fetched while the dock is closed.

use std::{
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    thread,
    time::{Duration, Instant},
};

use serde_json::{json, Value};
use tao::event_loop::EventLoopProxy;

use crate::{app::AppEvent, updater};

const REFRESH_EVERY: Duration = Duration::from_secs(30 * 60);
/// Sooner after a failure, so a network that was not up yet is picked up.
const RETRY_AFTER: Duration = Duration::from_secs(60);
const LOCATION_URL: &str = "https://ipapi.co/json/";
const FORECAST_URL: &str = "https://api.open-meteo.com/v1/forecast";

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

fn weather_json(city: &str, forecast: &Value) -> Option<String> {
    let current = forecast.get("current")?;
    let temperature = current.get("temperature_2m")?.as_f64()?;
    let code = current.get("weather_code")?.as_u64()?;
    let (description, icon) = condition(code);
    Some(
        json!({
            "city": city,
            "temp": temperature.round() as i64,
            "unit": "°C",
            "condition": description,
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

fn fetch() -> Result<String, String> {
    let agent = updater::agent()?;
    let location = get_json(agent.get(LOCATION_URL), "location lookup")?;
    let coordinate = |key: &str| {
        location
            .get(key)
            .and_then(Value::as_f64)
            .ok_or_else(|| format!("location lookup: no {key}"))
    };
    let latitude = coordinate("latitude")?;
    let longitude = coordinate("longitude")?;
    let city = location.get("city").and_then(Value::as_str).unwrap_or("");

    let request = agent
        .get(FORECAST_URL)
        .query("latitude", &latitude.to_string())
        .query("longitude", &longitude.to_string())
        .query("current", "temperature_2m,weather_code")
        .query("temperature_unit", "celsius");
    let forecast = get_json(request, "forecast")?;
    weather_json(city, &forecast).ok_or_else(|| "forecast had no current weather".to_string())
}

fn run(visibility: Receiver<bool>, proxy: EventLoopProxy<AppEvent>) {
    let mut is_visible = true;
    let mut next_fetch = Instant::now();
    loop {
        if is_visible && Instant::now() >= next_fetch {
            let (report, wait) = match fetch() {
                Ok(report) => (report, REFRESH_EVERY),
                Err(e) => {
                    eprintln!("weather: {e}");
                    let report = json!({ "error": "Weather unavailable" }).to_string();
                    (report, RETRY_AFTER)
                }
            };
            next_fetch = Instant::now() + wait;
            if proxy.send_event(AppEvent::Weather(report)).is_err() {
                return;
            }
        }

        // While hidden, sleep until the dock is shown again.
        let update = if is_visible {
            visibility.recv_timeout(next_fetch.saturating_duration_since(Instant::now()))
        } else {
            visibility.recv().map_err(RecvTimeoutError::from)
        };
        match update {
            Ok(visible) => is_visible = visible,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// Handle to the weather thread, which starts the first time the dock is shown.
#[derive(Default)]
pub struct Weather {
    visibility: Option<Sender<bool>>,
}

impl Weather {
    pub fn set_visible(&mut self, is_visible: bool, proxy: &EventLoopProxy<AppEvent>) {
        match &self.visibility {
            Some(sender) => {
                let _ = sender.send(is_visible);
            }
            None if is_visible => {
                let (sender, receiver) = mpsc::channel();
                let proxy = proxy.clone();
                thread::spawn(move || run(receiver, proxy));
                self.visibility = Some(sender);
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
