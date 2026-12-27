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
    c.set_font_face(&fonts.primary);
    c.set_font_size(66.);
    // Jersey 10 has proportional digits. Keep the colon and each digit in a fixed slot.
    let mut x = 0.;
    for (index, ch) in time.chars().enumerate() {
        let mut buf = [0; 4];
        let glyph = ch.encode_utf8(&mut buf);
        let slot = if glyph == ":" { 14. } else { 28. };
        let bounds = c.text_extents(glyph)?;
        let inset = ((slot - bounds.width()) / 2.).round();
        // Shift the entire row to preserve spacing even when the hour starts with 1.
        if index == 0 {
            x = -inset;
        }
        c.move_to(x + inset - bounds.x_bearing(), 38.);
        c.show_text(glyph)?;
        x += slot;
    }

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
