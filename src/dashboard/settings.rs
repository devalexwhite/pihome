use super::ui::{Edge, Fonts, Rect};
use cairo::Context;
use qrcode::{Color, QrCode};

// A little clockwork face with a wink and eight square teeth.
pub fn icon(c: &Context) -> Result<(), cairo::Error> {
    c.translate(24., 24.);
    for (color, width) in [(1., 4.), (0., 0.)] {
        c.set_source_rgb(color, color, color);
        for _ in 0..8 {
            c.rectangle(-4. - width / 2., -20. - width / 2., 8. + width, 10. + width);
            c.rotate(std::f64::consts::FRAC_PI_4);
        }
        c.new_sub_path();
        c.arc(0., 0., 16. + width / 2., 0., std::f64::consts::TAU);
        c.fill()?;
    }
    c.set_source_rgb(1., 1., 1.);
    c.arc(0., 0., 12., 0., std::f64::consts::TAU);
    c.fill()?;
    c.set_source_rgb(0., 0., 0.);
    for (x, y, w, h) in [
        (-7., -6., 4., 6.),
        (2., -4., 6., 3.),
        (-5., 3., 3., 2.),
        (-2., 5., 5., 2.),
        (3., 3., 3., 2.),
    ] {
        c.rectangle(x, y, w, h);
    }
    c.fill()
}

#[derive(Default)]
pub struct Settings {
    link: Option<QrCode>,
    hotspot: Option<QrCode>,
    joined: bool,
    note: String,
}

const STEP: Rect = Rect(48, 416, 304, 48);

impl Settings {
    pub fn show(&mut self, link: Option<&str>, wifi: Option<&str>, note: String) {
        self.link = link.and_then(|s| QrCode::new(s).ok());
        self.hotspot = wifi.and_then(|s| QrCode::new(s).ok());
        self.joined = false;
        self.note = note;
    }

    pub fn tap(&mut self, x: i32, y: i32) {
        if self.hotspot.is_some() && STEP.local(x, y).is_some() {
            self.joined = !self.joined;
        }
    }

    pub fn draw(&self, c: &Context, fonts: &Fonts, edge: Edge) -> Result<(), cairo::Error> {
        c.set_source_rgb(1., 1., 1.);
        c.paint()?;
        c.set_source_rgb(0., 0., 0.);
        c.set_line_width(1.);
        c.move_to(0.5, 0.);
        c.line_to(edge.bottom as f64 + 0.5, 480.);
        c.stroke()?;
        c.rectangle((edge.at(60) + 16).into(), 60., 368., 1.);
        c.fill()?;
        c.set_font_face(&fonts.primary);
        c.set_font_size(48.);
        c.move_to((edge.at(32) + 16).into(), 44.);
        c.show_text("Settings")?;
        c.set_font_face(&fonts.secondary);
        let center = |text: &str, y: i32, size: f64| {
            c.set_font_size(size);
            let x = (edge.at(y) + 200) as f64 - c.text_extents(text)?.x_advance() / 2.;
            c.move_to(x.round(), y.into());
            c.show_text(text)
        };
        let joining = self.hotspot.is_some() && !self.joined;
        let qr = if joining { &self.hotspot } else { &self.link };
        let Some(qr) = qr else {
            center(
                if self.note.is_empty() {
                    "Starting settings…"
                } else {
                    &self.note
                },
                240,
                16.,
            )?;
            if self.note.is_empty() || self.note.ends_with('…') {
                return Ok(());
            }
            return center("Close and reopen to retry", 280, 16.);
        };
        let count = qr.width();
        let unit = (264 / (count + 8)) as i32;
        let inset = count as i32 * unit / 2;
        let x = edge.at(204) + 200 - inset;
        for row in 0..count {
            for col in 0..count {
                if qr[(col, row)] == Color::Dark {
                    c.rectangle(
                        (x + col as i32 * unit).into(),
                        (204 - inset + row as i32 * unit).into(),
                        unit.into(),
                        unit.into(),
                    );
                }
            }
        }
        c.fill()?;
        center(
            if joining {
                "Scan to join PiHome Setup"
            } else {
                "Scan to open settings"
            },
            356,
            20.,
        )?;
        c.set_source_rgb(0.33, 0.33, 0.33);
        if joining {
            center("Then tap NEXT for the settings link", 392, 16.)?;
        } else if self.note.contains('\n') {
            for (i, line) in self.note.lines().enumerate() {
                center(line, 374 + i as i32 * 17, 14.)?;
            }
        } else {
            center(&self.note, 392, 16.)?;
        }
        if self.hotspot.is_some() {
            c.set_source_rgb(0., 0., 0.);
            let Rect(x, y, w, h) = STEP;
            c.rectangle((edge.at(y) + x).into(), y.into(), w.into(), h.into());
            c.fill()?;
            c.set_source_rgb(1., 1., 1.);
            center(if joining { "NEXT  >" } else { "<  WI-FI CODE" }, 446, 20.)?;
        } else {
            center("Keep this drawer open", 448, 16.)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_pairing_requires_explicit_step_and_resets_on_reconnect() {
        let mut settings = Settings::default();
        settings.show(
            Some("https://10.42.0.1/"),
            Some("WIFI:T:WPA;S:PiHome Setup;P:test1234;;"),
            String::new(),
        );
        settings.tap(200, 240);
        assert!(!settings.joined);
        settings.tap(200, 440);
        assert!(settings.joined);
        settings.show(Some("https://192.168.1.2/"), None, String::new());
        settings.tap(200, 440);
        assert!(!settings.joined && settings.hotspot.is_none());
    }
}
