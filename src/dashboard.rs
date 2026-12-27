mod clock;
pub mod landscape;
mod ui;

use cairo::{Context, Format, ImageSurface};
use chrono::{DateTime, Local};
use std::error::Error;
use sunrise::Coordinates;

pub const WIDTH: u32 = 800;
pub const HEIGHT: u32 = 480;

pub struct Dashboard {
    location: Coordinates,
    fonts: ui::Fonts,
    landscape: landscape::Landscape,
}

impl Dashboard {
    pub fn new(location: Coordinates) -> Result<Self, Box<dyn Error>> {
        Ok(Self {
            location,
            fonts: ui::Fonts::load()?,
            landscape: landscape::Landscape::new()?,
        })
    }

    pub fn update(&mut self, elapsed: std::time::Duration, weather: Option<landscape::Conditions>) {
        self.landscape.update(elapsed, weather);
    }

    pub fn render(&self, now: DateTime<Local>) -> Result<ImageSurface, cairo::Error> {
        let frame = ImageSurface::create(Format::ARgb32, WIDTH as i32, HEIGHT as i32)?;
        let c = Context::new(&frame)?;
        let light = landscape::Light::at(now.to_utc(), self.location);
        self.landscape.draw(&c, light)?;

        c.save()?;
        c.translate(16., 16.);
        c.rectangle(0., 0., clock::WIDTH, clock::HEIGHT);
        c.clip();
        clock::draw(&c, &self.fonts, now.naive_local(), light.night > 0.65)?;
        c.restore()?;
        Ok(frame)
    }
}
