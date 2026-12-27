mod clock;
mod ui;

use cairo::{Context, Format, ImageSurface};
use chrono::NaiveDateTime;
use std::error::Error;

pub const WIDTH: u32 = 800;
pub const HEIGHT: u32 = 480;

pub struct Dashboard {
    fonts: ui::Fonts,
}

impl Dashboard {
    pub fn new() -> Result<Self, Box<dyn Error>> {
        Ok(Self {
            fonts: ui::Fonts::load()?,
        })
    }

    pub fn render(&self, now: NaiveDateTime) -> Result<ImageSurface, cairo::Error> {
        let frame = ImageSurface::create(Format::ARgb32, WIDTH as i32, HEIGHT as i32)?;
        let c = Context::new(&frame)?;
        c.set_source_rgb(1., 1., 1.);
        c.paint()?;

        c.save()?;
        c.translate(16., 16.);
        c.rectangle(0., 0., clock::WIDTH, clock::HEIGHT);
        c.clip();
        clock::draw(&c, &self.fonts, now)?;
        c.restore()?;
        Ok(frame)
    }
}
