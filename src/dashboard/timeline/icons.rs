use super::Source;
use cairo::Context;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

impl Source {
    // One set of 24px glyphs for both the timeline and its larger filter buttons.
    pub fn draw_icon(self, c: &Context, x: f64, y: f64, scale: f64) -> Result<(), cairo::Error> {
        c.save()?;
        c.translate(x, y);
        c.scale(scale, scale);
        c.new_path();
        c.set_line_width(2.);
        match self {
            Self::Rss => {
                c.arc(-8., 8., 3., 0., TAU);
                c.fill()?;
                c.set_line_width(3.);
                for radius in [10., 18.] {
                    c.new_sub_path();
                    c.arc(-10., 10., radius, -FRAC_PI_2, 0.);
                }
            }
            Self::Email | Self::Gmail => {
                c.rectangle(-11., -8., 22., 16.);
                c.move_to(-11., -8.);
                c.line_to(0., 1.);
                c.line_to(11., -8.);
            }
            Self::Weather => {
                c.move_to(-7., 9.);
                c.arc(-7., 5., 4., FRAC_PI_2, 1.5 * PI);
                c.curve_to(-6., -6., 4., -6., 5., 0.);
                c.curve_to(13., -1., 13., 9., 6., 9.);
                c.close_path();
                c.new_sub_path();
                c.arc(4., -4., 4., PI, TAU + 1.2);
                for (x, y) in [(0., -1.), (-0.71, -0.71), (0.71, -0.71), (1., 0.)] {
                    c.move_to(4. + 6. * x, -4. + 6. * y);
                    c.line_to(4. + 9. * x, -4. + 9. * y);
                }
            }
            Self::Calendar | Self::GoogleCalendar => {
                c.rectangle(-10., -8., 20., 18.);
                c.move_to(-10., -2.);
                c.line_to(10., -2.);
                for x in [-5., 5.] {
                    c.move_to(x, -12.);
                    c.line_to(x, -5.);
                }
            }
            Self::VerseByDawn => {
                // Open book with a rising dawn sun above the spine.
                c.move_to(0., 9.);
                c.line_to(-10., 7.);
                c.line_to(-10., -3.);
                c.line_to(0., -1.);
                c.line_to(10., -3.);
                c.line_to(10., 7.);
                c.close_path();
                c.move_to(0., -1.);
                c.line_to(0., 9.);
                c.new_sub_path();
                c.arc(0., -4., 4., PI, TAU);
                for (dx, dy) in [(-0.71, -0.71), (0., -1.), (0.71, -0.71)] {
                    c.move_to(6. * dx, -4. + 6. * dy);
                    c.line_to(9. * dx, -4. + 9. * dy);
                }
            }
        }
        c.stroke()?;
        c.restore()
    }
}
