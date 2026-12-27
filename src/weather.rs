use crate::{
    dashboard::{
        landscape::Conditions,
        timeline::{Event, Source},
    },
    settings::Weather,
    sources::get,
};
use chrono::{DateTime, Local};
use serde::Deserialize;
use sunrise::Coordinates;

pub const HILLIARD: Coordinates = Coordinates::new(40.0334, -83.1582).unwrap();

#[derive(Deserialize)]
struct Forecast {
    current: Current,
    hourly: Hourly,
}
#[derive(Deserialize)]
struct Current {
    weather_code: u64,
    cloud_cover: u8,
}
#[derive(Deserialize)]
struct Hourly {
    time: Vec<i64>,
    temperature_2m: Vec<Option<f64>>,
    weather_code: Vec<Option<u64>>,
}

fn description(code: u64) -> &'static str {
    match code {
        0 => "Clear",
        1 => "Mostly clear",
        2 => "Partly cloudy",
        3 => "Overcast",
        45 | 48 => "Fog",
        51..=57 => "Drizzle",
        61..=67 => "Rain",
        71..=77 | 85..=86 => "Snow",
        80..=82 => "Showers",
        95..=99 => "Thunderstorms",
        _ => "Weather",
    }
}

pub fn fetch(w: &Weather) -> Result<(Conditions, Vec<Event>), &'static str> {
    let unit = if w.units == "F" {
        "fahrenheit"
    } else {
        "celsius"
    };
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={}&longitude={}\
        &current=weather_code,cloud_cover&hourly=temperature_2m,weather_code\
        &temperature_unit={unit}&timeformat=unixtime&past_days=1&forecast_days=3",
        w.latitude, w.longitude
    );
    let data: Forecast =
        serde_json::from_slice(&get(&url, None)?).map_err(|_| "Invalid forecast")?;
    let h = data.hourly;
    let events = h
        .time
        .into_iter()
        .zip(h.temperature_2m)
        .zip(h.weather_code)
        .filter_map(|((t, temp), code)| {
            Some(Event {
                at: DateTime::from_timestamp(t, 0)?.with_timezone(&Local),
                source: Source::Weather,
                title: format!("{:.0}°{} · {}", temp?, w.units, description(code?)),
                detail: w.location.clone(),
            })
        })
        .collect();
    Ok((
        Conditions::from_code(data.current.weather_code, data.current.cloud_cover),
        events,
    ))
}
