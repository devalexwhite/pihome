mod light;
use super::{HEIGHT, WIDTH};
use cairo::{Antialias, Context, Format, ImageSurface};
pub use light::Light;
use std::time::Duration;

pub const REFRESH: Duration = Duration::from_secs(15 * 60);

#[derive(Clone, Copy, Default, PartialEq, Debug)]
enum Precipitation {
    #[default]
    Dry,
    Rain,
    Snow,
    Storm,
}

#[derive(Clone, Copy, Default)]
pub struct Conditions {
    precipitation: Precipitation,
    cover: u8,
}

impl Conditions {
    pub fn from_code(code: u64, cover: u8) -> Self {
        use Precipitation::*;
        let precipitation = match code {
            51..=67 | 80..=82 => Rain,
            71..=77 | 85..=86 => Snow,
            95..=99 => Storm,
            _ => Dry,
        };
        Self {
            precipitation,
            cover: if precipitation == Dry {
                cover
            } else {
                cover.max(75)
            },
        }
    }
}

pub struct Landscape {
    paper: ImageSurface,
    skyline: cairo::Path,
    conditions: Conditions,
    depth: f64,
    time: f64,
}

impl Landscape {
    pub fn new() -> Result<Self, Box<dyn std::error::Error>> {
        let art = ImageSurface::create_from_png(&mut &include_bytes!("../../assets/pond.png")[..])?;
        let paper = ImageSurface::create(Format::ARgb32, WIDTH as i32, HEIGHT as i32)?;
        let c = Context::new(&paper)?;
        c.scale(
            WIDTH as f64 / art.width() as f64,
            HEIGHT as f64 / art.height() as f64,
        );
        c.set_source_surface(&art, 0., 0.)?;
        c.paint()?;
        c.identity_matrix();
        // Trace the first dark pixel in each column once, so the sun and
        // clouds pass behind the actual ridgeline and treetops.
        c.move_to(0., 0.);
        let stride = paper.stride() as usize;
        paper.with_data(|pixels| {
            for x in 0..WIDTH as usize {
                let y = (0..220)
                    .find(|y| {
                        let offset = y * stride + x * 4;
                        u32::from_ne_bytes(pixels[offset..offset + 4].try_into().unwrap()) & 255
                            < 202
                    })
                    .unwrap_or(220);
                c.line_to(x as f64, y as f64);
                c.line_to((x + 1) as f64, y as f64);
            }
        })?;
        c.line_to(WIDTH.into(), 0.);
        c.close_path();
        let skyline = c.copy_path()?;
        Ok(Self {
            paper,
            skyline,
            conditions: Conditions::default(),
            depth: 0.,
            time: 0.,
        })
    }

    pub fn update(&mut self, elapsed: Duration, weather: Option<Conditions>) {
        let time = elapsed.as_secs_f64();
        let rate = if self.conditions.precipitation == Precipitation::Snow {
            1. / 120.
        } else {
            -1. / 600.
        };
        self.depth = (self.depth + (time - self.time) * rate).clamp(0., 1.);
        self.time = time;
        if let Some(next) = weather {
            self.conditions = next;
        }
    }

    pub fn draw(&self, c: &Context, light: Light) -> Result<(), cairo::Error> {
        c.save()?;
        c.rectangle(0., 0., WIDTH.into(), HEIGHT.into());
        c.clip();
        c.set_antialias(Antialias::None);
        c.set_source_rgb(1., 1., 1.);
        c.paint()?;
        c.set_source_surface(&self.paper, 0., 0.)?;
        c.paint_with_alpha(0.29 + 0.14 * light.night)?;
        if self.depth > 0. {
            self.snowpack(c)?;
        }
        c.set_source_rgba(0., 0., 0., 0.60 * light.night);
        c.paint()?;
        c.save()?;
        c.append_path(&self.skyline);
        c.clip();
        light.sky(c, self.conditions.cover)?;
        self.sky(c, light.night)?;
        c.restore()?;
        light.cabin(c, self.time)?;
        match self.conditions.precipitation {
            Precipitation::Rain | Precipitation::Storm => self.rain(c, light.night)?,
            Precipitation::Snow => self.flakes(c)?,
            Precipitation::Dry => {}
        }
        c.restore()
    }

    fn sky(&self, c: &Context, night: f64) -> Result<(), cairo::Error> {
        let storm = self.conditions.precipitation == Precipitation::Storm;
        let phase = self.time % 23.;
        let flash = storm && (phase < 0.18 || (0.35..0.58).contains(&phase));
        // Staggered banks of pixel clouds, with a stippled underside.
        for i in 0..(self.conditions.cover as usize).div_ceil(9) {
            let x =
                (noise(i) * 1020. + self.time * (2. + noise(i + 64) * 4.)).rem_euclid(1060.) - 240.;
            let y = 21. + noise(i + 31) * 114.;
            let scale = 0.6 + noise(i + 17) * 0.7;
            let shade = if flash {
                0.98
            } else if storm {
                0.71
            } else {
                0.83
            };
            let shade = if night < 0.65 {
                shade - 0.81 * night
            } else {
                1. - 0.81 * night + if storm { 0.14 } else { 0.19 }
            };
            c.set_source_rgba(shade, shade, shade, 0.65);
            for col in 0..100 {
                let u = col as f64;
                let height = [
                    (13., 13.),
                    (29., 17. + noise(i + 9) * 7.),
                    (49., 20. + noise(i + 3) * 13.),
                    (71., 16. + noise(i + 7) * 6.),
                    (88., 12.),
                ]
                .into_iter()
                .map(|(center, r)| (r * r - (u - center) * (u - center)).max(0.).sqrt())
                .fold(0., f64::max);
                let h = (height * scale / 2.).round() * 2.;
                let left = x.floor() + 2. * u;
                c.rectangle(left, y.floor() - h * 0.5, 2., h * 0.5);
                for row in 0..(h / 4.) as usize {
                    if (row + col) % 2 == 0 {
                        c.rectangle(left, y.floor() - h + row as f64 * 2., 2., 2.);
                    }
                }
                c.rectangle(left, y.floor(), 2., (h * 0.14).floor());
                for row in 0..(h / 6.) as usize {
                    c.rectangle(
                        left + ((row + col) % 2) as f64,
                        y.floor() + (h * 0.14).floor() + row as f64 * 2.,
                        1.,
                        1.,
                    );
                }
            }
            c.fill()?;
        }
        if flash {
            c.set_source_rgba(1., 1., 1., 0.65 - 0.38 * night);
            c.paint()?;
        }
        Ok(())
    }

    fn rain(&self, c: &Context, night: f64) -> Result<(), cairo::Error> {
        let ink = if night > 0.62 { 0.93 } else { 0.27 };
        c.set_source_rgba(ink, ink, ink, 0.44);
        for i in 0..165 {
            let speed = 190. + noise(i + 290) * 130.;
            let y = (noise(i) * 500. + self.time * speed) % 500. - 10.;
            let x = (noise(i + 500) * 800. - y * 0.15).rem_euclid(800.);
            for j in 0..3 {
                c.rectangle(x.floor() - j as f64, y.floor() + j as f64 * 3., 1., 3.);
            }
        }
        c.fill()?;
        // Perspective-flattened rings stay inside the open water.
        for i in 0..34 {
            let x = 74. + noise(i) * 630.;
            let y = if x < 430. {
                345. + noise(i + 50) * 80.
            } else {
                398. + noise(i + 50) * 46.
            };
            let age = (self.time * 1.45 + noise(i + 100)) % 1.;
            c.set_source_rgba(ink, ink, ink, 0.54 * (1. - age));
            if age < 0.22 {
                c.rectangle(x - 2., y - 3., 1., 2.);
                c.rectangle(x + 2., y - 3., 1., 2.);
                c.fill()?;
            }
            c.save()?;
            c.translate(x, y);
            c.scale(1., 0.28);
            c.arc(0., 0., 2. + age * 13., 0., std::f64::consts::TAU);
            c.restore()?;
            c.set_line_width(1.);
            c.stroke()?;
        }
        Ok(())
    }

    fn flakes(&self, c: &Context) -> Result<(), cairo::Error> {
        for i in 0..215 {
            let t = self.time;
            let y = (noise(i) * 485. + t * (18. + noise(i + 400) * 21.)) % 485.;
            let x = (noise(i + 220) * 800. + t * 5. + (t + i as f64).sin() * 7.) % 800.;
            let size = if i % 3 == 0 { 3. } else { 2. };
            c.set_source_rgba(0.5, 0.5, 0.5, 0.48);
            c.rectangle(x.floor(), y.floor(), size, size);
            c.fill()?;
            c.set_source_rgb(1., 1., 1.);
            c.rectangle(x.floor(), y.floor() - 1., size - 1., size - 1.);
            c.fill()?;
        }
        Ok(())
    }

    fn snowpack(&self, c: &Context) -> Result<(), cairo::Error> {
        // Snow spreads over the sloping roof below the chimney.
        c.set_source_rgba(1., 1., 1., 0.82 * self.depth);
        c.move_to(631., 239.);
        for (x, y) in [
            (691., 241.),
            (691., 261.),
            (711., 271.),
            (742., 296.),
            (687., 296.),
        ] {
            c.line_to(x, y);
        }
        c.fill()?;
        // Trace the roof, chimney, bank and foreground rocks in artwork coordinates.
        c.set_source_rgba(1., 1., 1., 0.94);
        for &(x0, x1, y, slope, max) in &[
            (575, 631, 297., -1., 7.),
            (630, 691, 239., 0.04, 9.),
            (694, 719, 225., 0., 5.),
            (630, 687, 240., 1., 6.),
            (687, 752, 297., 0., 6.),
            (451, 517, 372., -0.32, 9.),
            (517, 800, 353., 0., 14.),
            (515, 800, 374., 0.035, 12.),
            (67, 124, 443., -0.18, 8.),
            (664, 712, 466., -0.08, 7.),
        ] {
            for x in x0..x1 {
                let base = y + (x - x0) as f64 * slope;
                let h = (max * self.depth * (0.75 + noise(x / 4) * 0.5)).round();
                c.rectangle(x as f64, base.round() - h, 1., h + 1.);
            }
        }
        c.fill()
    }
}

fn noise(index: usize) -> f64 {
    (((index as f64 + 1.) * 78.233).sin() * 43758.5453).rem_euclid(1.)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_weather_codes() {
        use Precipitation::*;
        for (code, expected) in [
            (0, Dry),
            (3, Dry),
            (51, Rain),
            (82, Rain),
            (73, Snow),
            (86, Snow),
            (95, Storm),
        ] {
            assert_eq!(Conditions::from_code(code, 100).precipitation, expected);
        }
    }

    #[test]
    fn snow_accumulates_then_melts_by_elapsed_time() {
        let mut scene = Landscape::new().unwrap();
        scene.update(Duration::ZERO, Some(Conditions::from_code(73, 100)));
        scene.update(Duration::from_secs(60), None);
        assert_eq!(scene.depth, 0.5);
        scene.update(Duration::from_secs(180), Some(Conditions::default()));
        assert_eq!(scene.depth, 1.);
        scene.update(Duration::from_secs(480), None);
        assert_eq!(scene.depth, 0.5);
        scene.update(Duration::from_secs(900), None);
        assert_eq!(scene.depth, 0.);
    }

    fn frame(scene: &Landscape, utc: &str) -> Vec<u8> {
        let mut surface = ImageSurface::create(Format::ARgb32, 800, 480).unwrap();
        let light = Light::at(utc.parse().unwrap(), crate::weather::HILLIARD);
        scene.draw(&Context::new(&surface).unwrap(), light).unwrap();
        let bytes = surface.data().unwrap().to_vec();
        bytes
    }

    const DAY: &str = "2026-12-27T17:00:00Z";
    const NIGHT: &str = "2026-12-28T03:00:00Z";

    #[test]
    fn cabin_lights_and_smoke_follow_darkness() {
        let mut scene = Landscape::new().unwrap();
        let day = frame(&scene, DAY);
        let night = frame(&scene, NIGHT);
        let pane = (305 * 800 + 616) * 4;
        assert!(night[pane] > day[pane]);
        scene.update(Duration::from_secs(2), None);
        assert!(day == frame(&scene, DAY));
        let later = frame(&scene, NIGHT);
        assert!((150..224).any(|y| {
            let start = (y * 800 + 650) * 4;
            night[start..start + 240] != later[start..start + 240]
        }));
    }

    #[test]
    fn weather_moves_in_daylight_twilight_and_darkness() {
        let mut scene = Landscape::new().unwrap();
        for utc in [DAY, "2026-12-27T22:13:00Z", NIGHT] {
            for code in [3, 63, 95, 73] {
                scene.conditions = Conditions::from_code(code, 100);
                scene.time = 0.;
                let first = frame(&scene, utc);
                scene.time = 1.;
                let later = frame(&scene, utc);
                // Exclude the chimney and reflections so their motion cannot pass the test.
                let rows = if code == 3 || code == 95 {
                    0..140
                } else {
                    330..480
                };
                assert!(
                    rows.into_iter().any(|y| {
                        let start = y * 800 * 4;
                        first[start..start + 400 * 4] != later[start..start + 400 * 4]
                    }),
                    "{code} at {utc}"
                );
            }
        }
    }
}
