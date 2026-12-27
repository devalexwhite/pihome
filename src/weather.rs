use crate::dashboard::landscape::{Conditions, REFRESH};
use std::{
    process::Command,
    sync::mpsc::{self, Receiver},
    thread,
    time::Duration,
};

use sunrise::Coordinates;

// Hilliard, Ohio 43026
pub const HILLIARD: Coordinates = Coordinates::new(40.0334, -83.1582).unwrap();

pub fn fetch(location: &Coordinates) -> Result<Conditions, Box<dyn std::error::Error>> {
    let url = format!("https://api.open-meteo.com/v1/forecast?latitude={}&longitude={}&current=weather_code,cloud_cover",location.lat(),location.lon());
    let result = Command::new("curl")
        .args(["-q", "-fsS", "--max-time", "10", &url])
        .output()?;
    if !result.status.success() {
        return Err(String::from_utf8_lossy(&result.stderr).into_owned().into());
    }
    let data: serde_json::Value = serde_json::from_slice(&result.stdout)?;
    let current = &data["current"];
    let code = current["weather_code"]
        .as_u64()
        .ok_or("missing weather code")?;
    let cover = current["cloud_cover"]
        .as_u64()
        .filter(|v| *v <= 100)
        .ok_or("invalid cloud cover")?;
    Ok(Conditions::from_code(code, cover as u8))
}

pub fn subscribe(location: Coordinates) -> Receiver<Conditions> {
    let (send, receive) = mpsc::channel();
    thread::spawn(move || loop {
        match fetch(&location) {
            Ok(conditions) => {
                if send.send(conditions).is_err() {
                    break;
                }
                thread::sleep(REFRESH);
            }
            Err(error) => {
                eprintln!("Weather update failed: {error}");
                thread::sleep(Duration::from_secs(60));
            }
        }
    });
    receive
}
