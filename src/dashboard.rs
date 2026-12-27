mod clock;
mod launcher;
mod tomato_timer;
use launcher::{App, Launcher};
use std::time::Duration;
use tomato_timer::TomatoTimer;
use ui::Rect;
const BAR: Rect = Rect(WIDTH as i32 - 64, 0, 64, HEIGHT as i32);
const SLIDE: Duration = Duration::from_millis(360);

#[derive(Default)]
struct Slide {
    position: Duration,
    opening: bool,
}

impl Slide {
    fn advance(&mut self, delta: Duration) {
        self.position = if self.opening {
            self.position.saturating_add(delta).min(SLIDE)
        } else {
            self.position.saturating_sub(delta)
        };
    }

    fn progress(&self) -> f64 {
        let t = self.position.as_secs_f64() / SLIDE.as_secs_f64();
        t * t * (3. - 2. * t)
    }

    fn timer_bounds(&self, timer: &TomatoTimer) -> Rect {
        if timer.finished() {
            Rect(
                200,
                -292 + (418. * self.progress()).round() as i32,
                400,
                292,
            )
        } else {
            Rect(
                16,
                HEIGHT as i32 - (84. * self.progress()).round() as i32,
                240,
                68,
            )
        }
    }
}
pub mod landscape;
mod ui;

use cairo::{Context, Format, ImageSurface};
use chrono::{DateTime, Local};
use std::error::Error;
use sunrise::Coordinates;

pub const WIDTH: u32 = 800;
pub const HEIGHT: u32 = 480;

pub struct Dashboard {
    slide: Slide,
    timer: Option<TomatoTimer>,
    elapsed: Duration,
    location: Coordinates,
    fonts: ui::Fonts,
    landscape: landscape::Landscape,
}

impl Dashboard {
    pub fn new(location: Coordinates) -> Result<Self, Box<dyn Error>> {
        Ok(Self {
            slide: Slide::default(),
            timer: None,
            elapsed: Duration::ZERO,
            location,
            fonts: ui::Fonts::load()?,
            landscape: landscape::Landscape::new()?,
        })
    }

    pub fn update(&mut self, elapsed: std::time::Duration, weather: Option<landscape::Conditions>) {
        self.slide.advance(elapsed.saturating_sub(self.elapsed));
        self.elapsed = elapsed;
        if !self.slide.opening && self.slide.position.is_zero() {
            self.timer = None;
        }
        if let Some(timer) = &mut self.timer {
            if self.slide.opening {
                timer.update(elapsed);
            }
        }
        self.landscape.update(elapsed, weather);
    }

    pub fn animating(&self) -> bool {
        let target = if self.slide.opening {
            SLIDE
        } else {
            Duration::ZERO
        };
        self.slide.position != target
            || self
                .timer
                .as_ref()
                .is_some_and(|timer| timer.animating(self.elapsed))
    }

    pub fn tap(&mut self, x: i32, y: i32) {
        if let Some((x, y)) = BAR.local(x, y) {
            if let Some(App::TomatoTimer) = Launcher::new().tap(x, y) {
                self.slide.opening = !self.slide.opening;
                if self.slide.opening {
                    self.timer = Some(TomatoTimer::default());
                }
            }
        } else if self.slide.opening {
            if let Some(timer) = &mut self.timer {
                if let Some((x, y)) = self.slide.timer_bounds(timer).local(x, y) {
                    timer.tap(x, y, self.elapsed);
                }
            }
        }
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
        BAR.draw(&c, || Launcher::new().draw(&c, self.slide.progress()))?;
        if let Some(timer) = &self.timer {
            self.slide.timer_bounds(timer).draw(&c, || {
                timer.draw(&c, &self.fonts, self.elapsed, light.night > 0.65)
            })?;
        }
        Ok(frame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn launcher_toggles_timer_mid_slide() {
        let mut d = Dashboard::new(crate::weather::HILLIARD).unwrap();
        d.tap(768, 240);
        assert!(d.animating());
        d.update(SLIDE / 2, None);
        let timer = d.timer.as_ref().unwrap();
        assert_eq!(d.slide.timer_bounds(timer).1, 438);
        d.tap(768, 240);
        assert!(!d.slide.opening);
        d.update(SLIDE, None);
        assert!(!d.animating());
        assert!(d.timer.is_none());
        d.tap(768, 240);
        d.update(SLIDE * 2, None);
        d.tap(672, 48);
        assert!(d.slide.opening);
        d.tap(232, 428);
        d.update(SLIDE * 2 + Duration::from_secs(1500), None);
        assert!(d.timer.as_ref().unwrap().finished());
        d.tap(768, 240);
        d.update(SLIDE * 3 + Duration::from_secs(1500), None);
        assert!(d.timer.is_none());
    }
}
