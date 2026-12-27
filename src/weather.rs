//! Weather for the right dock. Nothing is fetched while the dock is closed.

use std::{
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    thread,
    time::{Duration, Instant},
};

use serde_json::{json, Value};
use tao::event_loop::EventLoopProxy;

use crate::{app::AppEvent, places::Place, updater};

const REFRESH_EVERY: Duration = Duration::from_secs(30 * 60);
/// Sooner after a failure, so a network that was not up yet is picked up.
const RETRY_AFTER: Duration = Duration::from_secs(60);
const LOCATION_URL: &str = "https://ipapi.co/json/";
const FORECAST_URL: &str = "https://api.open-meteo.com/v1/forecast";

/// Doubles with each failure in a row, up to the usual refresh interval, so a service that
/// is down or refusing is not asked every minute.
fn retry_after(failures: u32) -> Duration {
    let doublings = failures.saturating_sub(1).min(5);
    (RETRY_AFTER * (1 << doublings)).min(REFRESH_EVERY)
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

/// The dock's weather card as JSON, from an Open-Meteo reply.
pub fn weather_json(city: &str, is_chosen: bool, forecast: &Value) -> Option<String> {
    let current = forecast.get("current")?;
    let temperature = current.get("temperature_2m")?.as_f64()?;
    let code = current.get("weather_code")?.as_u64()?;
    let (description, icon) = condition(code);
    Some(
        json!({
            "city": city,
            "chosen": is_chosen,
            "temp": temperature.round() as i64,
            // Unrounded, as converting the rounded figure can be a degree off.
            "celsius": temperature,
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

/// Looks up roughly where this PC is from its IP address.
fn locate(agent: &ureq::Agent) -> Result<Location, String> {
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
    Ok((city.to_owned(), latitude, longitude))
}

/// A city and its coordinates.
type Location = (String, f64, f64);

/// `located` keeps the looked-up location, so it is only asked for once a session.
fn fetch(place: Option<&Place>, located: &mut Option<Location>) -> Result<String, String> {
    let agent = updater::agent()?;
    let (city, latitude, longitude) = match place {
        Some(place) => (place.name.clone(), place.latitude, place.longitude),
        None => match located {
            Some(known) => known.clone(),
            None => located.insert(locate(&agent)?).clone(),
        },
    };

    let request = agent
        .get(FORECAST_URL)
        .query("latitude", &latitude.to_string())
        .query("longitude", &longitude.to_string())
        .query("current", "temperature_2m,weather_code")
        .query("temperature_unit", "celsius");
    let forecast = get_json(request, "forecast")?;
    weather_json(&city, place.is_some(), &forecast)
        .ok_or_else(|| "forecast had no current weather".to_string())
}

enum Command {
    Show(bool),
    Place(Option<Place>, u32),
}

fn run(commands: Receiver<Command>, mut place: Option<Place>, proxy: EventLoopProxy<AppEvent>) {
    let mut is_visible = true;
    let mut choice = 0;
    let mut next_fetch = Instant::now();
    let mut failures = 0;
    let mut located = None;
    loop {
        if is_visible && Instant::now() >= next_fetch {
            let (report, wait) = match fetch(place.as_ref(), &mut located) {
                Ok(report) => {
                    failures = 0;
                    (report, REFRESH_EVERY)
                }
                Err(e) => {
                    eprintln!("weather: {e}");
                    let report = json!({ "error": "Weather unavailable" }).to_string();
                    failures += 1;
                    (report, retry_after(failures))
                }
            };
            next_fetch = Instant::now() + wait;
            if proxy
                .send_event(AppEvent::Weather { report, choice })
                .is_err()
            {
                return;
            }
        }

        // While hidden, sleep until the dock is shown again.
        let update = if is_visible {
            commands.recv_timeout(next_fetch.saturating_duration_since(Instant::now()))
        } else {
            commands.recv().map_err(RecvTimeoutError::from)
        };
        match update {
            Ok(Command::Show(visible)) => is_visible = visible,
            Ok(Command::Place(chosen, number)) => {
                place = chosen;
                choice = number;
                failures = 0;
                next_fetch = Instant::now();
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// Handle to the weather thread, which starts the first time the dock is shown.
pub struct Weather {
    commands: Option<Sender<Command>>,
    place: Option<Place>,
    /// Counts the places chosen since the thread started.
    choice: u32,
}

impl Weather {
    pub fn new(place: Option<Place>) -> Self {
        Self {
            commands: None,
            place,
            choice: 0,
        }
    }

    /// `None` follows this PC's approximate location.
    pub fn set_place(&mut self, place: Option<Place>) {
        self.place = place.clone();
        if let Some(sender) = &self.commands {
            self.choice = self.choice.wrapping_add(1);
            let _ = sender.send(Command::Place(place, self.choice));
        }
    }

    /// Whether a report is for the place chosen now, not one that was still being fetched.
    pub fn is_current(&self, choice: u32) -> bool {
        choice == self.choice
    }

    pub fn set_visible(&mut self, is_visible: bool, proxy: &EventLoopProxy<AppEvent>) {
        match &self.commands {
            Some(sender) => {
                let _ = sender.send(Command::Show(is_visible));
            }
            None if is_visible => {
                let (sender, receiver) = mpsc::channel();
                let proxy = proxy.clone();
                let place = self.place.clone();
                thread::spawn(move || run(receiver, place, proxy));
                self.commands = Some(sender);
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
        let text = weather_json("Leeds", true, &forecast).unwrap();
        let value: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["city"], "Leeds");
        assert_eq!(value["temp"], 8);
        assert_eq!(value["celsius"], 7.6);
        assert_eq!(value["condition"], "Rain");
        assert_eq!(weather_json("", false, &json!({})), None);
    }

    #[test]
    fn retries_back_off_to_half_an_hour() {
        let minutes: Vec<u64> = (1..=7).map(|n| retry_after(n).as_secs() / 60).collect();
        assert_eq!(minutes, [1, 2, 4, 8, 16, 30, 30]);
        assert_eq!(retry_after(u32::MAX), REFRESH_EVERY);
    }

    #[test]
    fn unknown_weather_code_still_has_text() {
        assert_eq!(condition(1234).0, "Unknown");
        assert_eq!(condition(0).0, "Clear");
    }
}
