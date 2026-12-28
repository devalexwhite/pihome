mod clock;
mod drawer;
mod launcher;
pub mod settings;
pub mod t3;
pub mod timeline;
mod tomato_timer;
use launcher::Action;
use std::time::Duration;
use timeline::Timeline;
use tomato_timer::TomatoTimer;
use ui::{Edge, Rect};
const DRAWER_WIDTH: i32 = WIDTH as i32 / 2;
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

    fn timer_bounds(&self, timer: &TomatoTimer, available: i32) -> Rect {
        if timer.finished() {
            // Keep both completion buttons on the visible side of the drawer.
            let width = available.min(400);
            Rect(
                (available - width).min(200),
                -292 + (418. * self.progress()).round() as i32,
                width,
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
    pub t3: t3::Module,
    drawer: drawer::Drawer,
    pub settings: settings::Settings,
    show_settings: bool,
    pub timeline: Timeline,
    timer: Option<TomatoTimer>,
    elapsed: Duration,
    pub location: Coordinates,
    fonts: ui::Fonts,
    landscape: landscape::Landscape,
}

impl Dashboard {
    pub fn new(location: Coordinates) -> Result<Self, Box<dyn Error>> {
        Ok(Self {
            slide: Slide::default(),
            t3: Default::default(),
            drawer: Default::default(),
            settings: Default::default(),
            show_settings: false,
            timeline: Timeline::default(),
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
        self.timeline.update(elapsed);
        self.t3.update(elapsed);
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
        self.drawer.animating(self.elapsed)
            || (self.drawer.open && !self.show_settings && self.timeline.animating())
            || self.t3.animating()
            || self.slide.position != target
            || self
                .timer
                .as_ref()
                .is_some_and(|timer| timer.animating(self.elapsed))
    }

    fn launcher_bounds(&self) -> (Edge, f64) {
        let (top, bottom) = self.drawer.reveal(self.elapsed);
        let left =
            |progress: f64| WIDTH as i32 - 64 - (progress * DRAWER_WIDTH as f64).round() as i32;
        (
            Edge {
                top: left(top),
                bottom: left(bottom),
            },
            (top + bottom) / 2.,
        )
    }

    pub fn tap(&mut self, x: i32, y: i32) {
        if self.t3.modal() {
            self.t3.tap_modal(x, y);
            return;
        }
        let (bar, reveal) = self.launcher_bounds();
        if reveal == 0.
            && !self.timer.as_ref().is_some_and(TomatoTimer::finished)
            && self.t3.tap_panel(x, y)
        {
            return;
        }
        let left = bar.at(y);
        if (left..left + 64).contains(&x) {
            match launcher::tap(x, y, bar, reveal, self.show_settings) {
                Some(action @ (Action::ToggleTimeline | Action::Settings)) => {
                    if !self.drawer.open {
                        self.show_settings = matches!(action, Action::Settings);
                        self.timeline.reset();
                    }
                    self.drawer.toggle(self.elapsed)
                }
                Some(Action::Refresh) => self.timeline.refresh(self.elapsed),
                Some(Action::Filter(source)) => self.timeline.toggle_filter(source),
                Some(Action::T3) => self.t3.toggle(),
                Some(Action::TomatoTimer) => {
                    self.slide.opening = !self.slide.opening;
                    if self.slide.opening {
                        self.timer = Some(TomatoTimer::default());
                    }
                }
                None => {}
            }
        } else if self.settings_open() && x >= left + 64 {
            self.settings.tap(x - left - 64, y);
        } else if x < left && self.slide.opening {
            if let Some(timer) = &mut self.timer {
                let bounds = self.slide.timer_bounds(timer, bar.top.min(bar.bottom));
                if let Some((x, y)) = bounds.local(x, y) {
                    timer.tap(x, y, self.elapsed, bounds.2);
                }
            }
        }
    }

    pub fn timer_active(&self) -> bool {
        self.timer.as_ref().is_some_and(TomatoTimer::active)
    }

    pub fn settings_open(&self) -> bool {
        self.show_settings && self.drawer.open
    }
    pub fn scroll(&mut self, x: i32, y: i32, delta: i32, now: DateTime<Local>) {
        if self.t3.modal() {
            self.t3.scroll(delta);
            return;
        }
        let (bar, reveal) = self.launcher_bounds();
        if reveal == 0. && !self.timer.as_ref().is_some_and(TomatoTimer::finished) {
            self.t3.scroll_panel(x, y, delta);
        }
        if !self.show_settings
            && self.drawer.open
            && (0..HEIGHT as i32).contains(&y)
            && (bar.at(y) + 64..WIDTH as i32).contains(&x)
        {
            self.timeline.scroll(y, delta, now);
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
        let (bar, reveal) = self.launcher_bounds();
        if !self.timer.as_ref().is_some_and(TomatoTimer::finished) {
            self.t3.draw_panel(&c, &self.fonts, light.night > 0.65)?;
        }
        if let Some(timer) = &self.timer {
            let bounds = self.slide.timer_bounds(timer, bar.top.min(bar.bottom));
            bounds.draw(&c, || {
                timer.draw(&c, &self.fonts, self.elapsed, light.night > 0.65, bounds.2)
            })?;
        }
        bar.draw(&c, 64, |edge| {
            launcher::draw(
                &c,
                edge,
                self.slide.progress(),
                self.t3.open,
                reveal,
                self.show_settings,
                self.timeline.refresh_seconds(),
            )
        })?;
        if reveal > 0. {
            let border = bar.shifted(64);
            border.draw(&c, WIDTH as i32, |edge| {
                if self.show_settings {
                    self.settings.draw(&c, &self.fonts, edge)
                } else {
                    self.timeline.draw(&c, &self.fonts, edge, now)
                }
            })?;
            if !self.show_settings {
                launcher::draw_filter_indicator(&c, border, reveal, self.timeline.filter)?;
            }
        }
        self.t3.draw_modal(&c, &self.fonts)?;
        Ok(frame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gear_uses_the_common_drawer_without_timeline_filters() {
        let mut d = Dashboard::new(crate::weather::HILLIARD).unwrap();
        d.tap(768, 448);
        assert!(d.settings_open() && d.timer.is_none());
        d.update(SLIDE, None);
        assert_eq!(d.launcher_bounds().0.top, 336);
        d.tap(368, 88);
        assert!(!d.timeline.take_request());
        d.tap(368, 224);
        assert_eq!(d.timeline.filter, None);
        d.tap(368, 32);
        assert!(!d.settings_open());
        d.update(SLIDE * 2, None);
        d.tap(768, 32);
        assert!(d.drawer.open && !d.settings_open());
    }

    #[test]
    fn timeline_follows_launcher_and_replaces_the_app_targets() {
        use timeline::Source;
        let mut d = Dashboard::new(crate::weather::HILLIARD).unwrap();
        d.tap(768, 32);
        d.update(Duration::from_millis(60), None);
        let moving = d.launcher_bounds().0;
        assert!(moving.top < moving.bottom);
        d.tap(moving.at(32) + 32, 32);
        assert_eq!(d.launcher_bounds().0, moving);
        d.update(Duration::from_secs(1), None);
        assert_eq!(d.launcher_bounds().0.top, 736);

        d.tap(768, 32);
        d.update(Duration::from_secs(2), None);
        assert_eq!(d.launcher_bounds().0.top, 336);
        d.tap(768, 448);
        assert!(d.timer.is_none());
        d.tap(368, 280);
        assert_eq!(d.timeline.filter, Some(Source::Calendar));
        d.tap(368, 336);
        assert_eq!(d.timeline.filter, Some(Source::Weather));
        d.tap(368, 336);
        assert_eq!(d.timeline.filter, None);
        d.tap(368, 448);
        assert_eq!(d.timeline.filter, Some(Source::Rss));
        d.tap(368, 32);
        d.update(Duration::from_secs(3), None);
        assert!(!d.animating());
        d.tap(768, 32);
        assert_eq!(d.timeline.filter, None);
    }

    #[test]
    fn timer_finishes_and_can_restart_beside_the_timeline() {
        let mut d = Dashboard::new(crate::weather::HILLIARD).unwrap();
        d.tap(768, 388);
        d.update(SLIDE, None);
        d.tap(232, 428);
        assert!(d.timer_active());
        d.tap(768, 32);
        d.update(SLIDE + Duration::from_secs(1500), None);
        assert!(d.timer.as_ref().unwrap().finished());
        assert!(!d.timer_active());
        d.tap(496, 368);
        assert!(d.timer.as_ref().unwrap().finished());
        d.tap(248, 368);
        assert!(!d.timer.as_ref().unwrap().finished());
    }

    #[test]
    fn launcher_toggles_timer_mid_slide() {
        let mut d = Dashboard::new(crate::weather::HILLIARD).unwrap();
        d.tap(768, 240);
        assert!(d.timer.is_none());
        d.tap(768, 388);
        assert!(d.animating());
        d.update(SLIDE / 2, None);
        let timer = d.timer.as_ref().unwrap();
        assert_eq!(
            d.slide.timer_bounds(timer, d.launcher_bounds().0.top).1,
            438
        );
        d.tap(768, 388);
        assert!(!d.slide.opening);
        d.update(SLIDE, None);
        assert!(!d.animating());
        assert!(d.timer.is_none());
        d.tap(768, 388);
        d.update(SLIDE * 2, None);
        d.tap(672, 48);
        assert!(d.slide.opening);
        d.tap(232, 428);
        d.update(SLIDE * 2 + Duration::from_secs(1500), None);
        assert!(d.timer.as_ref().unwrap().finished());
        d.tap(768, 388);
        d.update(SLIDE * 3 + Duration::from_secs(1500), None);
        assert!(d.timer.is_none());
    }
}
