mod tomato;
use super::ui::{time_reading, Fonts, Rect};
use cairo::Context;
use std::time::Duration;
pub use tomato::draw_icon;

const FOCUS: Duration = Duration::from_secs(25 * 60);
const BREAK: Duration = Duration::from_secs(5 * 60);
const ACTION: Rect = Rect(192, 8, 48, 48);

#[derive(Default, Debug, PartialEq)]
enum Phase {
    #[default]
    Ready,
    Focus(Duration),
    Paused(Duration),
    Break(Duration),
    Finished(Duration),
}

fn finished_buttons(width: i32) -> (Rect, Rect) {
    let button = width / 2 - 16;
    (
        Rect(12, 216, button, 56),
        Rect(width / 2 + 4, 216, button, 56),
    )
}

const MORPH: Duration = Duration::from_millis(220);
const ALERT: Duration = Duration::from_secs(4);

#[derive(Default)]
pub struct TomatoTimer {
    phase: Phase,
    morph_end: Duration,
}

impl TomatoTimer {
    pub fn update(&mut self, now: Duration) {
        if let Phase::Focus(end) | Phase::Break(end) = self.phase {
            if now >= end {
                self.phase = Phase::Finished(end);
            }
        }
    }

    pub fn animating(&self, now: Duration) -> bool {
        now < self.morph_end
    }

    fn pause_fraction(&self, now: Duration) -> f64 {
        let remaining = self.morph_end.saturating_sub(now).as_secs_f64() / MORPH.as_secs_f64();
        let t = if matches!(self.phase, Phase::Focus(_)) {
            1. - remaining
        } else {
            remaining
        };
        t * t * (3. - 2. * t)
    }

    pub fn active(&self) -> bool {
        matches!(
            self.phase,
            Phase::Focus(_) | Phase::Break(_) | Phase::Paused(_)
        )
    }

    pub fn finished(&self) -> bool {
        matches!(self.phase, Phase::Finished(_))
    }

    pub fn tap(&mut self, x: i32, y: i32, now: Duration, width: i32) {
        if self.finished() {
            let (rest, restart) = finished_buttons(width);
            if rest.local(x, y).is_some() {
                self.phase = Phase::Break(now + BREAK);
            } else if restart.local(x, y).is_some() {
                self.phase = Phase::Focus(now + FOCUS);
            }
            return;
        }
        if ACTION.local(x, y).is_some() {
            if !matches!(self.phase, Phase::Break(_)) {
                // Reversing mid-morph only retraces the distance already traveled.
                let remaining = self.morph_end.saturating_sub(now);
                self.morph_end = now + MORPH.saturating_sub(remaining);
            }
            self.phase = match self.phase {
                Phase::Ready => Phase::Focus(now + FOCUS),
                Phase::Focus(end) => Phase::Paused(end - now),
                Phase::Paused(left) => Phase::Focus(now + left),
                Phase::Break(_) => Phase::Ready,
                Phase::Finished(_) => unreachable!(),
            };
        }
    }

    pub fn draw(
        &self,
        c: &Context,
        fonts: &Fonts,
        now: Duration,
        dark: bool,
        width: i32,
    ) -> Result<(), cairo::Error> {
        let (title, left) = match self.phase {
            Phase::Finished(end) => return draw_finished(c, fonts, now - end, dark, width),
            Phase::Ready => ("FOCUS TIME!", FOCUS),
            Phase::Focus(end) => ("FOCUS", end.saturating_sub(now)),
            Phase::Paused(left) => ("PAUSED", left),
            Phase::Break(end) => ("REST", end.saturating_sub(now)),
        };
        tomato::draw(c, &self.phase, now, false, dark)?;
        c.save()?;
        c.translate(80., 0.);
        let ink = if dark { 1. } else { 0. };
        let countdown = if dark { 0.82 } else { 85. / 255. };
        c.set_source_rgb(countdown, countdown, countdown);
        let seconds = left.as_secs_f64().ceil() as u64;
        c.save()?;
        // Keep the countdown on the clock baseline at a smaller size.
        let scale = 48. / 66.;
        c.translate(0., 38. * (1. - scale));
        c.scale(scale, scale);
        time_reading(
            c,
            fonts,
            &format!("{:02}:{:02}", seconds / 60, seconds % 60),
        )?;
        c.restore()?;
        let secondary = if dark { 0.95 } else { 0.16 };
        c.set_source_rgb(secondary, secondary, secondary);
        c.set_font_face(&fonts.secondary);
        c.set_font_size(16.);
        c.move_to(-c.text_extents(title)?.x_bearing(), 60.);
        c.show_text(title)?;
        c.restore()?;
        c.set_source_rgb(ink, ink, ink);
        ACTION.draw(c, || {
            match self.phase {
                Phase::Finished(_) => unreachable!(),
                Phase::Ready | Phase::Paused(_) | Phase::Focus(_) => {
                    // Split the triangle vertically. Each half unfolds into one bar.
                    let t = self.pause_fraction(now);
                    let mix = |a: f64, b: f64| a + (b - a) * t;
                    let segment = |left, right, h1, h2| {
                        c.move_to(left, 24. - h1);
                        c.line_to(right, 24. - h2);
                        c.line_to(right, 24. + h2);
                        c.line_to(left, 24. + h1);
                        c.close_path();
                    };
                    segment(mix(16., 14.), mix(26., 21.), mix(13., 12.), mix(6.5, 12.));
                    segment(mix(26., 27.), mix(36., 34.), mix(6.5, 12.), mix(0., 12.));
                }
                Phase::Break(_) => {
                    c.move_to(12., 12.);
                    c.line_to(30., 24.);
                    c.line_to(12., 36.);
                    c.rectangle(31., 12., 5., 24.);
                }
            }
            c.fill()
        })
    }
}

fn draw_finished(
    c: &Context,
    fonts: &Fonts,
    elapsed: Duration,
    dark: bool,
    width: i32,
) -> Result<(), cairo::Error> {
    c.save()?;
    c.translate((width / 2 - 114).into(), 0.);
    c.scale(3., 3.);
    tomato::draw(c, &Phase::Ready, elapsed, elapsed < ALERT, dark)?;
    c.restore()?;
    let ink = if dark { 1. } else { 0. };
    let (rest, restart) = finished_buttons(width);
    for (bounds, label, fill) in [(rest, "TAKE A REST", ink), (restart, "RESTART", 1. - ink)] {
        bounds.draw(c, || {
            c.set_source_rgb(fill, fill, fill);
            c.paint()?;
            c.set_source_rgb(ink, ink, ink);
            c.set_line_width(1.);
            c.rectangle(0.5, 0.5, (bounds.2 - 1).into(), 55.);
            c.stroke()?;
            c.set_source_rgb(1. - fill, 1. - fill, 1. - fill);
            c.set_font_face(&fonts.secondary);
            c.set_font_size(20.);
            c.move_to(
                ((bounds.2 as f64 - c.text_extents(label)?.x_advance()) / 2.).round(),
                35.,
            );
            c.show_text(label)
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cycle() {
        let mut timer = TomatoTimer::default();
        timer.tap(216, 32, Duration::ZERO, 400);
        timer.update(FOCUS);
        assert_eq!(timer.phase, Phase::Finished(FOCUS));
        let choice = FOCUS + Duration::from_secs(60);
        timer.update(choice);
        assert!(timer.finished());
        timer.tap(100, 240, choice, 400);
        assert_eq!(timer.phase, Phase::Break(choice + BREAK));
        timer.update(choice + BREAK);
        assert!(timer.finished());
        timer.tap(300, 240, choice + BREAK, 400);
        assert_eq!(timer.phase, Phase::Focus(choice + BREAK + FOCUS));
    }
    #[test]
    fn restart_or_skip() {
        let mut timer = TomatoTimer {
            phase: Phase::Finished(FOCUS),
            ..Default::default()
        };
        timer.tap(300, 240, FOCUS, 400);
        assert_eq!(timer.phase, Phase::Focus(FOCUS * 2));
        timer.update(FOCUS * 2);
        timer.tap(100, 240, FOCUS * 2, 400);
        timer.tap(216, 32, FOCUS * 2, 400);
        assert_eq!(timer.phase, Phase::Ready);
    }
    #[test]
    fn morph_reverses_in_place() {
        let mut timer = TomatoTimer::default();
        timer.tap(216, 32, Duration::ZERO, 400);
        let mid = MORPH / 2;
        assert_eq!(timer.pause_fraction(mid), 0.5);
        timer.tap(216, 32, mid, 400);
        assert_eq!(timer.pause_fraction(mid), 0.5);
        assert_eq!(timer.pause_fraction(MORPH), 0.);
        assert!(!timer.animating(MORPH));
        timer.tap(216, 32, MORPH, 400);
        assert_eq!(timer.pause_fraction(MORPH * 2), 1.);
    }
    #[test]
    fn pause_and_resume() {
        let mut timer = TomatoTimer::default();
        timer.tap(216, 32, Duration::ZERO, 400);
        timer.tap(216, 32, Duration::from_secs(1), 400);
        timer.update(FOCUS);
        timer.tap(216, 32, FOCUS, 400);
        assert_eq!(
            timer.phase,
            Phase::Focus(FOCUS * 2 - Duration::from_secs(1))
        );
    }
}
