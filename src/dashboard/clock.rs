use super::ui::Fonts;
use cairo::Context;
use chrono::NaiveDateTime;

pub const WIDTH: f64 = 160.;
pub const HEIGHT: f64 = 68.;

fn labels(now: NaiveDateTime) -> (String, String) {
    (
        now.format("%H:%M").to_string(),
        now.format("%a, %b %-d").to_string().to_ascii_uppercase(),
    )
}

pub fn draw(
    c: &Context,
    fonts: &Fonts,
    now: NaiveDateTime,
    dark: bool,
) -> Result<(), cairo::Error> {
    let (time, date) = labels(now);
    let ink = if dark { 1. } else { 0. };
    c.set_source_rgb(ink, ink, ink);
    super::ui::time_reading(c, fonts, &time)?;
    let secondary = if dark { 0.95 } else { 0.16 };
    c.set_source_rgb(secondary, secondary, secondary);
    c.set_font_face(&fonts.secondary);
    c.set_font_size(16.);
    c.move_to(-c.text_extents(&date)?.x_bearing(), 60.);
    c.show_text(&date)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_day_rollover_and_24_hour_format() {
        for (input, time, date) in [
            ("2026-12-31T23:59:59", "23:59", "THU, DEC 31"),
            ("2027-01-01T00:00:00", "00:00", "FRI, JAN 1"),
            ("2027-01-01T09:05:00", "09:05", "FRI, JAN 1"),
            ("2027-01-01T12:00:00", "12:00", "FRI, JAN 1"),
        ] {
            assert_eq!(labels(input.parse().unwrap()), (time.into(), date.into()));
        }
    }
}
