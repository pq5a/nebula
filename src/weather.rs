//! Weather for the dock. Nothing is fetched while the dock is closed.

use std::{
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    thread,
    time::{Duration, Instant},
};

use serde_json::{json, Value};
use tao::event_loop::EventLoopProxy;

use crate::{alarm, app::AppEvent, places::Place, updater};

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

fn condition(code: u64, is_day: bool) -> (&'static str, &'static str) {
    match code {
        0 if !is_day => ("Clear", "🌙"),
        0 => ("Clear", "☀️"),
        1 if !is_day => ("Mainly clear", "🌙"),
        1 => ("Mainly clear", "🌤️"),
        2 if !is_day => ("Partly cloudy", "☁️"),
        2 => ("Partly cloudy", "⛅"),
        3 => ("Overcast", "☁️"),
        45 | 48 => ("Fog", "🌫️"),
        51..=57 if !is_day => ("Drizzle", "🌧️"),
        51..=57 => ("Drizzle", "🌦️"),
        61..=67 | 80..=82 => ("Rain", "🌧️"),
        71..=77 | 85 | 86 => ("Snow", "🌨️"),
        95..=99 => ("Thunderstorm", "⛈️"),
        _ => ("Unknown", "🌡️"),
    }
}

/// What the dock's weather card shows, from an Open-Meteo reply.
pub fn weather_json(city: &str, forecast: &Value) -> Option<Value> {
    let current = forecast.get("current")?;
    let temperature = current.get("temperature_2m")?.as_f64()?;
    let code = current.get("weather_code")?.as_u64()?;
    let is_day = current.get("is_day").and_then(Value::as_u64) != Some(0);
    let (description, icon) = condition(code, is_day);
    Some(json!({
        "city": city,
        // Unrounded, as converting a rounded figure can be a degree off.
        "celsius": temperature,
        "condition": description,
        "icon": icon,
    }))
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
fn fetch(place: Option<&Place>, located: &mut Option<Location>) -> Result<Value, String> {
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
        .query("current", "temperature_2m,weather_code,is_day")
        .query("temperature_unit", "celsius");
    let forecast = get_json(request, "forecast")?;
    weather_json(&city, &forecast).ok_or_else(|| "forecast had no current weather".to_string())
}

enum Command {
    Show(bool),
    Place(Option<Place>, u32),
}

/// What the card shows, and how the last tries went.
#[derive(Default)]
struct Reports {
    /// The last good one, and when it was fetched.
    last: Option<(Value, u64)>,
    failures: u32,
}

impl Reports {
    /// The report to show after a try, and how long to wait before the next. A failure leaves
    /// the last good report up, with the time it is from.
    fn next(&mut self, result: Result<Value, String>, now: u64) -> (String, Duration) {
        match result {
            Ok(report) => {
                let text = report.to_string();
                *self = Self {
                    last: Some((report, now)),
                    failures: 0,
                };
                (text, REFRESH_EVERY)
            }
            Err(e) => {
                eprintln!("weather: {e}");
                self.failures += 1;
                let report = match &self.last {
                    Some((report, at)) => {
                        let mut old = report.clone();
                        old["at"] = json!(at);
                        old
                    }
                    None => json!({ "error": "Weather unavailable" }),
                };
                (report.to_string(), retry_after(self.failures))
            }
        }
    }
}

/// `send` gets each report with the number of the place it is for, and says whether anyone still
/// listens.
fn run(
    commands: Receiver<Command>,
    mut place: Option<Place>,
    mut fetch: impl FnMut(Option<&Place>) -> Result<Value, String>,
    mut send: impl FnMut(String, u32) -> bool,
) {
    let mut is_visible = true;
    let mut choice = 0;
    let mut next_fetch = Instant::now();
    let mut reports = Reports::default();
    loop {
        if is_visible && Instant::now() >= next_fetch {
            let (report, wait) = reports.next(fetch(place.as_ref()), alarm::now_ms());
            next_fetch = Instant::now() + wait;
            if !send(report, choice) {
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
                reports = Reports::default();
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
    is_visible: bool,
}

impl Weather {
    pub fn new(place: Option<Place>) -> Self {
        Self {
            commands: None,
            place,
            choice: 0,
            is_visible: false,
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
        if is_visible == self.is_visible {
            return;
        }
        self.is_visible = is_visible;
        match &self.commands {
            Some(sender) => {
                let _ = sender.send(Command::Show(is_visible));
            }
            None if is_visible => {
                let (sender, receiver) = mpsc::channel();
                let proxy = proxy.clone();
                let place = self.place.clone();
                let mut located = None;
                thread::spawn(move || {
                    run(
                        receiver,
                        place,
                        |place| fetch(place, &mut located),
                        |report, choice| {
                            let event = AppEvent::Weather { report, choice };
                            proxy.send_event(event).is_ok()
                        },
                    );
                });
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
        let value = weather_json("Leeds", &forecast).unwrap();
        assert_eq!(value["city"], "Leeds");
        assert_eq!(value["celsius"], 7.6);
        assert_eq!(value["condition"], "Rain");
        assert_eq!(weather_json("", &json!({})), None);
    }

    #[test]
    fn retries_back_off_to_half_an_hour() {
        let minutes: Vec<u64> = (1..=7).map(|n| retry_after(n).as_secs() / 60).collect();
        assert_eq!(minutes, [1, 2, 4, 8, 16, 30, 30]);
        assert_eq!(retry_after(u32::MAX), REFRESH_EVERY);
    }

    #[test]
    fn unknown_weather_code_still_has_text() {
        assert_eq!(condition(1234, true).0, "Unknown");
        assert_eq!(condition(0, true).0, "Clear");
        assert_eq!(condition(1, true).0, "Mainly clear");
    }

    #[test]
    fn there_is_no_sun_at_night() {
        let forecast = |is_day: u64| json!({ "current": { "temperature_2m": 1.0, "weather_code": 0, "is_day": is_day } });
        let icon = |is_day| weather_json("", &forecast(is_day)).unwrap()["icon"].clone();
        assert_eq!((icon(1), icon(0)), (json!("☀️"), json!("🌙")));
        for code in 0..100 {
            let (_, icon) = condition(code, false);
            assert!(!["☀️", "🌤️", "⛅", "🌦️"].contains(&icon), "{code}");
        }
    }

    #[test]
    fn a_failure_keeps_the_last_report() {
        let mut reports = Reports::default();
        let (text, wait) = reports.next(Err("x".into()), 1);
        assert_eq!(text, r#"{"error":"Weather unavailable"}"#);
        assert_eq!(wait, RETRY_AFTER);
        let report = json!({ "city": "Leeds" });
        let (text, wait) = reports.next(Ok(report.clone()), 2);
        assert_eq!((text, wait), (report.to_string(), REFRESH_EVERY));
        for (failures, now) in [(1, 3), (2, 4)] {
            let (text, wait) = reports.next(Err("x".into()), now);
            assert_eq!(text, r#"{"at":2,"city":"Leeds"}"#);
            assert_eq!(wait, retry_after(failures));
        }
    }

    fn place(name: &str) -> Place {
        Place {
            name: name.into(),
            region: String::new(),
            country: String::new(),
            latitude: 1.0,
            longitude: 1.0,
            timezone: "UTC".into(),
        }
    }

    /// The places that are fetched, with the number each report is sent under.
    fn fetched(commands: Vec<Command>) -> Vec<(String, u32)> {
        let (sender, receiver) = mpsc::channel();
        for command in commands {
            sender.send(command).unwrap();
        }
        drop(sender);
        let mut sent = Vec::new();
        run(
            receiver,
            None,
            |place| Ok(json!(place.map_or("here", |place| &place.name))),
            |report, choice| {
                sent.push((serde_json::from_str(&report).unwrap(), choice));
                true
            },
        );
        sent
    }

    #[test]
    fn a_new_place_is_fetched_at_once_if_the_card_can_be_seen() {
        let here = ("here".to_owned(), 0);
        let leeds = ("Leeds".to_owned(), 1);
        let choose = || Command::Place(Some(place("Leeds")), 1);
        assert_eq!(fetched(vec![]), std::slice::from_ref(&here));
        assert_eq!(fetched(vec![choose()]), [here.clone(), leeds.clone()]);
        assert_eq!(
            fetched(vec![Command::Show(false), choose()]),
            std::slice::from_ref(&here)
        );
        assert_eq!(
            fetched(vec![Command::Show(false), choose(), Command::Show(true)]),
            [here.clone(), leeds]
        );
        // Shown again before the next one is due.
        assert_eq!(
            fetched(vec![Command::Show(false), Command::Show(true)]),
            [here]
        );
    }

    #[test]
    fn reports_for_an_earlier_place_are_not_current() {
        let (sender, commands) = mpsc::channel();
        let mut weather = Weather::new(None);
        weather.commands = Some(sender);
        assert!(weather.is_current(0));
        weather.set_place(Some(place("Leeds")));
        assert!(!weather.is_current(0) && weather.is_current(1));
        assert!(matches!(commands.recv(), Ok(Command::Place(Some(_), 1))));
    }
}
