use super::noise;
use cairo::Context;
use chrono::{DateTime, TimeDelta, Utc};
use sunrise::{Coordinates, SolarDay, SolarEvent};

#[derive(Clone, Copy)]
pub struct Light {
    pub night: f64,
    progress: f64,
}

impl Light {
    pub fn at(now: DateTime<Utc>, location: Coordinates) -> Self {
        // Select the solar date even if the host uses a different time zone.
        let date = (now + TimeDelta::seconds((location.lon() * 240.) as i64)).date_naive();
        let day = SolarDay::new(location, date);
        let (Some(rise), Some(set)) = (
            day.event_time(SolarEvent::Sunrise),
            day.event_time(SolarEvent::Sunset),
        ) else {
            return Self {
                night: 0.,
                progress: 0.5,
            };
        };
        let progress = (now - rise).num_seconds() as f64 / (set - rise).num_seconds() as f64;
        let margin = (now - rise).min(set - now).num_seconds() as f64;
        // Ease from night to day over the hour centered on each horizon crossing.
        let t = (0.5 - margin / 3600.).clamp(0., 1.);
        Self {
            night: t * t * (3. - 2. * t),
            progress,
        }
    }

    pub fn sky(self, c: &Context, cover: u8) -> Result<(), cairo::Error> {
        let shade = 1. - 0.81 * self.night;
        c.set_source_rgb(shade, shade, shade);
        c.paint()?;
        let visibility = 1. - 0.68 * cover as f64 / 100.;
        if self.night > 0. {
            c.set_source_rgba(1., 1., 1., self.night.powi(3) * visibility * 0.68);
            for i in 0..85 {
                let x = (noise(i + 32) * 800.).floor();
                let y = (noise(i + 165) * 190.).floor();
                if i % 11 == 0 {
                    c.rectangle(x - 2., y, 5., 1.);
                    c.rectangle(x, y - 2., 1., 5.);
                } else {
                    let size = 1. + (i % 2) as f64;
                    c.rectangle(x, y, size, size);
                }
            }
            c.fill()?;
            // A small crescent cut out in horizontal pixel rows.
            c.set_source_rgba(1., 1., 1., self.night.powi(3) * visibility * 0.9);
            for row in -19..=19 {
                let y = row as f64;
                let a = (400. - y * y).sqrt().round();
                let b = (400. - (y + 7.).powi(2)).max(0.).sqrt().round();
                c.rectangle(481. - a, 52. + y, (a + 10. - b).clamp(0., 2. * a), 1.);
            }
            c.fill()?;
        }
        if (-0.15..1.20).contains(&self.progress) {
            let p = self.progress;
            let x = (165. + 495. * p).round();
            let arc = (p * std::f64::consts::PI).sin();
            let y = (193. - 34. * p - 130. * arc.min(0.) * 2. - 130. * arc.max(0.)).round();
            c.set_source_rgba(0.5, 0.5, 0.5, 0.48 + 0.13 * visibility);
            for row in -26..=26 {
                let dy = row as f64;
                let half = (27. * 27. - dy * dy).sqrt().round();
                c.rectangle(x - half, y + dy, 2. * half, 1.);
            }
            c.fill()?;
            c.set_source_rgba(1., 1., 1., 0.92);
            for row in -24..=24 {
                let dy = row as f64;
                let half = (25. * 25. - dy * dy).sqrt().round();
                if row < 8 {
                    c.rectangle(x - half, y + dy, 2. * half, 1.);
                } else {
                    for col in -(half as i32)..half as i32 {
                        if (row + col) % 2 == 0 {
                            c.rectangle(x + col as f64, y + dy, 1., 1.);
                        }
                    }
                }
            }
            c.fill()?;
        }
        Ok(())
    }

    pub fn cabin(self, c: &Context, time: f64) -> Result<(), cairo::Error> {
        let shade = 0.72 + 0.28 * self.night;
        c.set_source_rgb(shade, shade, shade);
        for (left, top, w, h) in [(612., 300., 11., 10.), (703., 303., 9., 8.)] {
            for x in [left, left + w + 2.] {
                for y in [top, top + h + 2.] {
                    c.rectangle(x, y, w, h);
                }
            }
        }
        c.fill()?;
        // Suppress the baked-in bright panes in the reflection while unlit.
        c.set_source_rgba(0.72, 0.72, 0.72, 0.86 * (1. - self.night));
        c.rectangle(612., 398., 24., 25.);
        c.rectangle(703., 403., 20., 20.);
        c.fill()?;
        if self.night == 0. {
            return Ok(());
        }
        // Broken window reflections on the pond.
        c.set_source_rgba(1., 1., 1., 0.54 * self.night);
        for i in 0..18 {
            let x = if i % 2 == 0 { 624. } else { 713. };
            let width = 5. + noise(i) * 16.;
            c.rectangle(
                x - width / 2. + (time * 1.4 + i as f64).sin() * 3.,
                402. + i as f64 * 1.5,
                width,
                1.,
            );
        }
        c.fill()?;
        // Slowly rising, widening wisps dissipate above the chimney.
        for i in 0..32 {
            let age = (time / 12. + i as f64 / 32.).fract();
            let x = 706. - age * 39. + (age * 10. - time * 0.6).sin() * age * 13.;
            let y = 224. - age * 78.;
            let width = 5. + age * 17.;
            c.set_source_rgba(1., 1., 1., self.night * (1. - age) * 0.48);
            for j in 0..14 {
                c.rectangle(
                    (x + width * (noise(i * 14 + j) - 0.5)).round(),
                    (y + noise(i + j) * 4.).round(),
                    2.,
                    2.,
                );
            }
            c.fill()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::weather::HILLIARD;
    #[test]
    fn follows_seasonal_sunrise_and_sunset_in_ohio() {
        let at = |utc: &str| Light::at(utc.parse().unwrap(), HILLIARD);
        assert_eq!(at("2026-06-21T11:00:00Z").night, 0.);
        assert_eq!(at("2026-12-21T11:00:00Z").night, 1.);
        assert_eq!(at("2026-06-22T00:00:00Z").night, 0.);
        assert_eq!(at("2026-12-22T00:00:00Z").night, 1.);
        let dawn = at("2026-12-27T12:55:00Z");
        let noon = at("2026-12-27T17:30:00Z");
        let dusk = at("2026-12-27T22:13:00Z");
        assert!((0.2..0.8).contains(&dawn.night));
        assert!((0.2..0.8).contains(&dusk.night));
        assert!(dawn.progress < noon.progress && noon.progress < dusk.progress);
    }
}
