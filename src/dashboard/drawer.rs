use super::ui::{Edge, Fonts};
use cairo::Context;
use std::time::Duration;
// Fraction of the journey traveled by (top, bottom), every 30 ms.
// The top whips out first, then the bottom swings through and springs back.
const BEAT: Duration = Duration::from_millis(30);
const OPEN: &[(f64, f64)] = &[
    (0., 0.),
    (0.76, 0.),
    (0.94, 0.),
    (1.04, 0.10),
    (1.09, 0.65),
    (1.08, 0.86),
    (1.04, 1.),
    (1.01, 1.06),
    (1., 1.09),
    (1., 1.06),
    (1., 1.025),
    (1., 1.),
];
const CLOSE: &[(f64, f64)] = &[
    (0., 0.),
    (0.26, 0.),
    (0.54, 0.),
    (0.76, 0.05),
    (1., 0.52),
    (1., 0.80),
    (1., 1.),
];

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Panel {
    #[default]
    Timeline,
    Apps,
    Settings,
}

pub fn heading(c: &Context, fonts: &Fonts, edge: Edge, title: &str) -> Result<(), cairo::Error> {
    c.set_source_rgb(1., 1., 1.);
    c.paint()?;
    c.set_source_rgb(0., 0., 0.);
    c.set_line_width(1.);
    c.move_to(0.5, 0.);
    c.line_to(edge.bottom as f64 + 0.5, super::HEIGHT.into());
    c.stroke()?;
    c.rectangle((edge.at(60) + 16).into(), 60., 368., 1.);
    c.fill()?;
    c.set_font_face(&fonts.primary);
    c.set_font_size(48.);
    c.move_to((edge.at(32) + 16).into(), 44.);
    c.show_text(title)
}

#[derive(Default)]
pub struct Drawer {
    pub panel: Panel,
    pub open: bool,
    progress_from: f64,
    from: (f64, f64),
    changed_at: Duration,
}

impl Drawer {
    pub fn toggle(&mut self, now: Duration) {
        self.from = self.reveal(now);
        self.progress_from = self.progress(now);
        self.changed_at = now;
        self.open = !self.open;
    }
    fn keyframes(&self) -> &'static [(f64, f64)] {
        if self.open {
            OPEN
        } else {
            CLOSE
        }
    }

    // Animate the contents independently of the spring in the edges.
    pub fn progress(&self, now: Duration) -> f64 {
        let t = (now - self.changed_at)
            .div_duration_f64(self.duration())
            .min(1.);
        if self.open {
            self.progress_from + (1. - self.progress_from) * t
        } else {
            // Lead the closing edge so icons shrink before they go offscreen.
            self.progress_from * (1. - t) * (1. - 0.5 * t)
        }
    }

    fn duration(&self) -> Duration {
        BEAT * (self.keyframes().len() - 1) as u32
    }

    pub fn animating(&self, now: Duration) -> bool {
        (self.open || self.from != (0., 0.)) && now - self.changed_at < self.duration()
    }

    pub fn reveal(&self, now: Duration) -> (f64, f64) {
        let frames = self.keyframes();
        let t = (now - self.changed_at).as_secs_f64() / BEAT.as_secs_f64();
        let end = if self.open { 1. } else { 0. };
        let i = t as usize;
        if i >= frames.len() - 1 {
            return (end, end);
        }
        let travel = |from: f64, a: f64, b: f64| from + (end - from) * (a + (b - a) * t.fract());
        (
            travel(self.from.0, frames[i].0, frames[i + 1].0),
            travel(self.from.1, frames[i].1, frames[i + 1].1),
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn drawer_overshoots_settles_and_reverses_without_a_jump() {
        let mut timeline = Drawer::default();
        timeline.toggle(Duration::ZERO);
        assert!(timeline.animating(Duration::ZERO));
        let (top, bottom) = timeline.reveal(BEAT * 2);
        assert!(top > 0.9 && bottom == 0.);
        assert!(timeline.reveal(BEAT * 4).0 > 1.);
        assert!(timeline.reveal(BEAT * 8).1 > 1.);
        let settled = BEAT * 11;
        assert_eq!(timeline.reveal(settled), (1., 1.));
        assert!(!timeline.animating(settled));

        timeline.toggle(settled);
        let mid_close = settled + BEAT * 3;
        let before = timeline.reveal(mid_close);
        assert!(before.0 < before.1);
        timeline.toggle(mid_close);
        assert_eq!(timeline.reveal(mid_close), before);
        assert_eq!(timeline.reveal(mid_close + settled), (1., 1.));
    }
}
