use super::ui::Rect;
use cairo::Context;

#[derive(Clone, Copy)]
pub enum App {
    TomatoTimer,
}

pub struct Launcher {
    apps: Vec<App>,
}

impl Launcher {
    pub fn new() -> Self {
        Self {
            apps: vec![App::TomatoTimer],
        }
    }

    fn slot(&self, index: usize) -> Rect {
        Rect(
            8,
            240 - 28 * self.apps.len() as i32 + 56 * index as i32,
            48,
            56,
        )
    }

    pub fn tap(&self, x: i32, y: i32) -> Option<App> {
        self.apps
            .iter()
            .enumerate()
            .find_map(|(i, app)| self.slot(i).local(x, y).map(|_| *app))
    }

    pub fn draw(&self, c: &Context, indicator_opacity: f64) -> Result<(), cairo::Error> {
        if self.apps.is_empty() {
            return Ok(());
        }
        // Repeat a two-pixel checker, leaving alternate pixels transparent.
        let tile = cairo::ImageSurface::create(cairo::Format::ARgb32, 2, 2)?;
        let dots = Context::new(&tile)?;
        dots.set_source_rgb(1., 1., 1.);
        dots.rectangle(0., 0., 1., 1.);
        dots.rectangle(1., 1., 1., 1.);
        dots.fill()?;
        let pattern = cairo::SurfacePattern::create(tile);
        pattern.set_extend(cairo::Extend::Repeat);
        c.set_source(&pattern)?;
        c.paint()?;
        for (i, app) in self.apps.iter().enumerate() {
            let slot = self.slot(i);
            if matches!(app, App::TomatoTimer) && indicator_opacity > 0. {
                let gray = 85. / 255.;
                c.set_source_rgba(gray, gray, gray, indicator_opacity);
                c.rectangle((slot.0 + slot.2).into(), (slot.1 + 11).into(), 4., 36.);
                c.fill()?;
            }
            slot.draw(c, || match app {
                App::TomatoTimer => super::tomato_timer::draw_icon(c),
            })?;
        }
        Ok(())
    }
}
