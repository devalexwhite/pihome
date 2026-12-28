use super::ui::{Fonts, Rect};
use cairo::Context;
use std::time::Duration;
pub(super) const POP: Duration = Duration::from_millis(240);
pub(super) const WINDOW: Rect = Rect(64, 32, 672, 416);
pub(super) const CLOSE: Rect = Rect(608, 8, 56, 48);

#[derive(Default)]
pub struct Dialog {
    pub title: String,
    pub subtitle: String,
    pub modal_lines: Vec<(bool, String)>,
    pop: Duration,
    modal_open: bool,
    closing: bool,
    origin_x: i32,
    origin_y: i32,
    scroll: i32,
}
impl Dialog {
    pub fn set_text(&mut self, text: &str) {
        self.scroll = 0;
        self.modal_lines = text
            .replace('\0', "")
            .lines()
            .flat_map(|line| {
                let mut lines = vec![String::new()];
                let mut n = 0;
                for word in line.split_whitespace() {
                    if n > 0 && n + 1 + word.chars().count() > 62 {
                        lines.push(String::new());
                        n = 0;
                    }
                    if n > 0 {
                        lines.last_mut().unwrap().push(' ');
                        n += 1;
                    }
                    for ch in word.chars() {
                        if n == 62 {
                            lines.push(String::new());
                            n = 0;
                        }
                        lines.last_mut().unwrap().push(ch);
                        n += 1;
                    }
                }
                lines
            })
            .map(|s| (false, s))
            .collect();
    }
    pub fn open(&mut self, x: i32, y: i32) {
        self.modal_open = true;
        self.closing = false;
        self.scroll = 0;
        self.origin_x = x;
        self.origin_y = y;
    }
    pub fn modal(&self) -> bool {
        self.modal_open
    }
    pub fn animating(&self) -> bool {
        self.closing || (self.modal_open && self.pop < POP)
    }
    pub fn update(&mut self, dt: Duration) {
        if self.closing {
            self.pop = self.pop.saturating_sub(dt);
            if self.pop.is_zero() {
                self.closing = false;
                self.modal_open = false;
                self.scroll = 0;
            }
        } else if self.modal_open {
            self.pop = (self.pop + dt).min(POP);
        }
    }

    fn max_scroll(&self) -> i32 {
        (self.modal_lines.len() as i32 * 24 + 16 - 324).max(0)
    }

    pub fn scroll(&mut self, delta: i32) {
        if self.modal_open {
            self.scroll = self
                .scroll
                .saturating_add(delta)
                .clamp(0, self.max_scroll());
        }
    }

    pub fn tap_modal(&mut self, x: i32, y: i32) {
        if self.closing || self.pop < POP {
            return;
        }
        let Some((lx, ly)) = WINDOW.local(x, y) else {
            self.closing = true;
            return;
        };
        if CLOSE.local(lx, ly).is_some() {
            self.closing = true;
        }
    }

    pub fn draw_modal(&self, c: &Context, fonts: &Fonts) -> Result<(), cairo::Error> {
        if !self.modal() {
            return Ok(());
        }
        let t = self.pop.as_secs_f64() / POP.as_secs_f64();
        let width_scale = 1. - (1. - (t * 1.6).min(1.)).powi(3);
        let u = ((t - 0.12) / 0.88).max(0.) - 1.;
        let height_scale = 1. + 2.6 * u.powi(3) + 1.6 * u.powi(2);

        c.set_source_rgba(1., 1., 1., 0.68 * t);
        c.paint()?;

        c.save()?;
        let ox = if self.origin_x == 0 {
            536.
        } else {
            self.origin_x as f64
        };
        let oy = if self.origin_y == 0 {
            96.
        } else {
            self.origin_y as f64
        };
        c.translate(
            ox + (400. - ox) * width_scale,
            oy + (240. - oy) * height_scale,
        );
        c.scale(0.5 + width_scale * 0.5, 0.12 + height_scale * 0.88);
        c.translate(-336., -208.);

        Rect(0, 0, 672, 416).draw(c, || {
            // Crisp paper card
            c.set_source_rgb(0., 0., 0.);
            c.rectangle(0., 0., 672., 416.);
            c.fill()?;
            c.set_source_rgb(1., 1., 1.);
            c.rectangle(1., 1., 670., 414.);
            c.fill()?;

            // Close X
            c.set_source_rgb(0., 0., 0.);
            c.set_line_width(3.);
            c.move_to(626., 22.);
            c.line_to(646., 42.);
            c.move_to(646., 22.);
            c.line_to(626., 42.);
            c.stroke()?;

            // Title & subtitle
            c.set_font_face(&fonts.primary);
            c.set_font_size(40.);
            c.set_source_rgb(0., 0., 0.);
            c.move_to(20., 40.);
            c.show_text(&self.title)?;

            c.set_font_face(&fonts.secondary);
            c.set_font_size(16.);
            c.set_source_rgb(0.33, 0.33, 0.33);
            c.move_to(20., 62.);
            c.show_text(&self.subtitle)?;

            c.set_source_rgb(0.75, 0.75, 0.75);
            c.rectangle(16., 74., 640., 1.);
            c.fill()?;

            // Scrollable body
            let view_h = 324;
            Rect(16, 80, 640, view_h).draw(c, || {
                c.set_font_face(&fonts.secondary);
                c.set_font_size(16.);
                let start = (self.scroll / 24) as usize;
                for (i, (heading, line)) in self.modal_lines.iter().enumerate().skip(start).take(16)
                {
                    let y = 24 + i as i32 * 24 - self.scroll;
                    if *heading {
                        c.set_source_rgb(0.33, 0.33, 0.33);
                    } else {
                        c.set_source_rgb(0., 0., 0.);
                    }
                    c.move_to(4., y.into());
                    c.show_text(line)?;
                }
                if self.max_scroll() > 0 {
                    let h = (view_h * view_h / (view_h + self.max_scroll())).max(16);
                    let sy = ((view_h - h) as i64 * self.scroll as i64 / self.max_scroll() as i64)
                        as i32;
                    c.set_source_rgb(0.33, 0.33, 0.33);
                    c.rectangle(636., sy.into(), 4., h.into());
                    c.fill()?;
                }
                Ok(())
            })
        })?;
        c.restore()
    }
}
