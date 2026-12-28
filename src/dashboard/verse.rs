use super::ui::{dithered_paper, Fonts, Rect};
use crate::verse_by_dawn::{plan_detail, plan_title, DailyResponse};
use cairo::Context;
use std::{
    f64::consts::{PI, TAU},
    time::Duration,
};

pub const PANEL_WIDTH: i32 = 368;
const MAX_CARD_LINES: usize = 4;
const CARD_CHARS: usize = 35;
const MODAL_CHARS: usize = 62;
const SLIDE: Duration = Duration::from_millis(180);
const POP: Duration = Duration::from_millis(240);
const WINDOW: Rect = Rect(64, 32, 672, 416);
const CLOSE: Rect = Rect(608, 8, 56, 48);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Unconfigured,
    Loading,
    Loaded(DailyResponse),
    Error(String),
}

#[derive(Default)]
pub struct Module {
    pub open: bool,
    pub state: State,
    slide: Duration,
    pop: Duration,
    modal_open: bool,
    closing: bool,
    origin_x: i32,
    origin_y: i32,
    pressed: Option<(i32, i32)>,
    scroll: i32,
    modal_lines: Vec<(bool, String)>,
    retry_requested: bool,
    now: Duration,
}

impl Module {
    pub fn toggle(&mut self) {
        self.open = !self.open;
        self.pressed = None;
        if !self.open {
            self.modal_open = false;
            self.closing = false;
            self.pop = Duration::ZERO;
        }
    }

    pub fn set_unconfigured(&mut self) {
        self.state = State::Unconfigured;
        self.modal_lines.clear();
        self.modal_open = false;
        self.closing = false;
        self.pop = Duration::ZERO;
    }

    pub fn set_loading(&mut self) {
        if !matches!(self.state, State::Loaded(_)) {
            self.state = State::Loading;
        }
    }

    pub fn set_data(&mut self, data: DailyResponse) {
        self.modal_lines = build_modal_lines(&data);
        self.scroll = self.scroll.clamp(0, self.max_scroll());
        self.state = State::Loaded(data);
    }

    pub fn set_error(&mut self, message: impl Into<String>) {
        self.state = State::Error(message.into());
        self.modal_lines.clear();
        self.modal_open = false;
        self.closing = false;
        self.pop = Duration::ZERO;
    }

    pub fn take_retry(&mut self) -> bool {
        std::mem::take(&mut self.retry_requested)
    }

    pub fn modal(&self) -> bool {
        self.modal_open || self.closing
    }

    pub fn progress(&self) -> f64 {
        self.slide.as_secs_f64() / SLIDE.as_secs_f64()
    }

    pub fn update(&mut self, now: Duration) {
        let dt = now.saturating_sub(self.now);
        self.now = now;
        self.slide = if self.open {
            (self.slide + dt).min(SLIDE)
        } else {
            self.slide.saturating_sub(dt)
        };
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

    pub fn animating(&self) -> bool {
        self.slide != if self.open { SLIDE } else { Duration::ZERO }
            || self.closing
            || (self.modal_open && self.pop < POP)
    }

    fn body_lines(&self) -> Vec<String> {
        match &self.state {
            State::Unconfigured => wrap_lines(
                "Add your API token in Settings to show the daily verse.",
                CARD_CHARS,
                MAX_CARD_LINES,
            ),
            State::Loading => vec!["Loading daily verse…".into()],
            State::Error(msg) => wrap_lines(msg, CARD_CHARS, MAX_CARD_LINES),
            State::Loaded(daily) => wrap_lines(&daily.verse.text, CARD_CHARS, MAX_CARD_LINES),
        }
    }

    pub fn panel_size(&self) -> (i32, i32) {
        let lines = self.body_lines().len().clamp(1, MAX_CARD_LINES) as i32;
        // Header (38) + body (lines * 21) + footer (28) + padding (18)
        let height = (38 + lines * 21 + 28 + 18).clamp(112, 176);
        (PANEL_WIDTH, height)
    }

    pub fn panel_bounds(&self, anchor: Option<(i32, i32)>) -> Rect {
        let (w, h) = self.panel_size();
        let t = self.progress();
        let ease = (1. - t).powi(3);
        let p = anchor.map_or(
            super::widgets::Point {
                x: 720 - w,
                y: 16,
            },
            |(x, y)| super::widgets::clamp(x, y, w, h),
        );
        let y = if p.y + h / 2 < super::HEIGHT as i32 / 2 {
            p.y - ((p.y + h) as f64 * ease).round() as i32
        } else {
            p.y + ((super::HEIGHT as i32 - p.y) as f64 * ease).round() as i32
        };
        Rect(p.x, y, w, h)
    }

    pub fn cancel_press(&mut self) {
        self.pressed = None;
    }

    pub fn tap_panel_in(&mut self, bounds: Rect, x: i32, y: i32) -> bool {
        self.pressed = None;
        if !self.open || bounds.local(x, y).is_none() {
            return false;
        }
        self.pressed = Some((x, y));
        true
    }

    pub fn release_in(&mut self, bounds: Rect, x: i32, y: i32) {
        let Some((sx, sy)) = self.pressed.take() else {
            return;
        };
        if sx.abs_diff(x) > 8 || sy.abs_diff(y) > 12 || bounds.local(x, y).is_none() {
            return;
        }
        match &self.state {
            State::Error(_) => {
                self.retry_requested = true;
                self.state = State::Loading;
            }
            State::Loaded(_) => {
                self.modal_open = true;
                self.closing = false;
                self.scroll = 0;
                self.origin_x = bounds.0 + bounds.2 / 2;
                self.origin_y = bounds.1 + bounds.3 / 2;
            }
            State::Unconfigured | State::Loading => {}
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

    pub fn draw_panel_at(
        &self,
        c: &Context,
        fonts: &Fonts,
        dark: bool,
        bounds: Rect,
    ) -> Result<(), cairo::Error> {
        if self.slide.is_zero() {
            return Ok(());
        }
        bounds.draw(c, || self.draw_panel_local(c, fonts, dark, bounds.2, bounds.3))
    }

    pub fn draw_panel_local(
        &self,
        c: &Context,
        fonts: &Fonts,
        _dark: bool,
        width: i32,
        height: i32,
    ) -> Result<(), cairo::Error> {
        dithered_paper(c, if self.pressed.is_some() { 0.72 } else { 0.54 })?;

        let ink = 0.;
        let secondary = 0.22;
        let rule = 0.48;

        // Border
        c.set_source_rgb(ink, ink, ink);
        c.set_line_width(1.);
        c.rectangle(0.5, 0.5, (width - 1) as f64, (height - 1) as f64);
        c.stroke()?;

        let (heading, badge, footer_left, footer_right) = match &self.state {
            State::Unconfigured => (
                "Verse by Dawn".to_owned(),
                String::new(),
                "Configure in Settings".to_owned(),
                String::new(),
            ),
            State::Loading => (
                "Verse by Dawn".to_owned(),
                String::new(),
                "Syncing…".to_owned(),
                String::new(),
            ),
            State::Error(_) => (
                "Verse by Dawn".to_owned(),
                "ERR".to_owned(),
                "TAP TO RETRY".to_owned(),
                String::new(),
            ),
            State::Loaded(daily) => {
                let heading = daily.verse.reference.trim().to_owned();
                let badge = daily.verse.translation.trim().to_owned();
                let date_label = if !daily.label.trim().is_empty() {
                    daily.label.trim().to_owned()
                } else {
                    daily.date.trim().to_owned()
                };
                let plans_summary = if daily.plans.is_empty() {
                    String::new()
                } else {
                    let done = daily
                        .plans
                        .iter()
                        .filter(|p| p.completed_today || p.complete)
                        .count();
                    let total = daily.plans.len();
                    if done == total {
                        if total == 1 {
                            "✓ Plan done".into()
                        } else {
                            format!("✓ {done}/{total} plans")
                        }
                    } else {
                        format!("{done}/{total} plans done")
                    }
                };
                (heading, badge, date_label, plans_summary)
            }
        };

        // Header: reference in Jersey 10, translation badge in IBM Plex Mono.
        c.set_font_face(&fonts.primary);
        c.set_font_size(28.);
        c.set_source_rgb(ink, ink, ink);
        c.move_to(12., 28.);
        c.show_text(&truncate_chars(&heading, 24))?;

        if !badge.is_empty() {
            c.set_font_face(&fonts.secondary);
            c.set_font_size(14.);
            let ext = c.text_extents(&badge)?;
            let bw = ext.x_advance().ceil() + 10.;
            let bx = width as f64 - 12. - bw;
            c.set_source_rgb(ink, ink, ink);
            c.rectangle(bx, 10., bw, 20.);
            c.fill()?;
            c.set_source_rgb(1. - ink, 1. - ink, 1. - ink);
            c.move_to(bx + 5., 25.);
            c.show_text(&badge)?;
        }

        // Divider
        c.set_source_rgb(rule, rule, rule);
        c.rectangle(12., 36., (width - 24) as f64, 1.);
        c.fill()?;

        // Scripture body
        c.set_font_face(&fonts.secondary);
        c.set_font_size(16.);
        c.set_source_rgb(ink, ink, ink);
        let lines = self.body_lines();
        for (i, line) in lines.iter().enumerate() {
            c.move_to(12., 58. + i as f64 * 21.);
            c.show_text(line)?;
        }

        // Footer
        let footer_y = (height - 12) as f64;
        c.set_font_size(14.);
        c.set_source_rgb(secondary, secondary, secondary);
        if !footer_left.is_empty() {
            c.move_to(12., footer_y);
            c.show_text(&truncate_chars(&footer_left, 22))?;
        }
        if !footer_right.is_empty() {
            let right_text = truncate_chars(&footer_right, 18);
            let ext = c.text_extents(&right_text)?;
            c.move_to(width as f64 - 12. - ext.x_advance(), footer_y);
            c.show_text(&right_text)?;
        }

        Ok(())
    }

    pub fn draw_modal(&self, c: &Context, fonts: &Fonts) -> Result<(), cairo::Error> {
        if !self.modal() {
            return Ok(());
        }
        let State::Loaded(daily) = &self.state else {
            return Ok(());
        };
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
            c.show_text(&truncate_chars(&daily.verse.reference, 30))?;

            c.set_font_face(&fonts.secondary);
            c.set_font_size(16.);
            c.set_source_rgb(0.33, 0.33, 0.33);
            let subtitle = match (
                daily.verse.translation.trim().is_empty(),
                daily.label.trim().is_empty(),
            ) {
                (false, false) => format!(
                    "{} · {}",
                    daily.verse.translation.trim(),
                    daily.label.trim()
                ),
                (false, true) => daily.verse.translation.trim().to_owned(),
                (true, false) => daily.label.trim().to_owned(),
                (true, true) => daily.date.trim().to_owned(),
            };
            c.move_to(20., 62.);
            c.show_text(&subtitle)?;

            c.set_source_rgb(0.75, 0.75, 0.75);
            c.rectangle(16., 74., 640., 1.);
            c.fill()?;

            // Scrollable body
            let view_h = 324;
            Rect(16, 80, 640, view_h).draw(c, || {
                c.set_font_face(&fonts.secondary);
                c.set_font_size(16.);
                let start = (self.scroll / 24) as usize;
                for (i, (heading, line)) in self
                    .modal_lines
                    .iter()
                    .enumerate()
                    .skip(start)
                    .take(16)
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

fn truncate_chars(s: &str, max: usize) -> String {
    let clean = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if clean.chars().count() > max {
        format!(
            "{}…",
            clean.chars().take(max.saturating_sub(1)).collect::<String>()
        )
    } else {
        clean
    }
}

pub fn wrap_lines(text: &str, max_chars: usize, max_lines: usize) -> Vec<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut overflowed = false;

    for word in words {
        let word_len = word.chars().count();
        let curr_len = current.chars().count();
        if current.is_empty() {
            if word_len <= max_chars {
                current.push_str(word);
            } else {
                current.push_str(&word.chars().take(max_chars).collect::<String>());
            }
        } else if curr_len + 1 + word_len <= max_chars {
            current.push(' ');
            current.push_str(word);
        } else {
            if lines.len() + 1 >= max_lines {
                overflowed = true;
                break;
            }
            lines.push(std::mem::take(&mut current));
            if word_len <= max_chars {
                current.push_str(word);
            } else {
                current.push_str(&word.chars().take(max_chars).collect::<String>());
            }
        }
    }
    if !current.is_empty() {
        if overflowed {
            let trimmed: String = current.chars().take(max_chars.saturating_sub(1)).collect();
            lines.push(format!("{}…", trimmed.trim_end()));
        } else {
            lines.push(current);
        }
    }
    lines
}

fn build_modal_lines(daily: &DailyResponse) -> Vec<(bool, String)> {
    let mut lines = Vec::new();
    for line in wrap_lines(&daily.verse.text, MODAL_CHARS, 20) {
        lines.push((false, line));
    }
    if !daily.verse.reflection.trim().is_empty() {
        lines.push((false, String::new()));
        lines.push((true, "REFLECTION".into()));
        for line in wrap_lines(&daily.verse.reflection, MODAL_CHARS, 30) {
            lines.push((false, line));
        }
    }
    if !daily.plans.is_empty() {
        lines.push((false, String::new()));
        lines.push((true, "READING PLANS".into()));
        for plan in &daily.plans {
            lines.push((
                false,
                format!("{} — {}", plan_title(plan), plan_detail(plan)),
            ));
        }
    }
    lines
}

/// 48x48 launcher icon: open book with a rising dawn sun.
pub fn icon(c: &Context) -> Result<(), cairo::Error> {
    c.save()?;
    c.translate(24., 26.);
    // White halo behind the icon for legibility on the dithered launcher.
    c.new_path();
    c.move_to(0., 14.);
    c.line_to(-16., 11.);
    c.line_to(-16., -5.);
    c.line_to(0., -2.);
    c.line_to(16., -5.);
    c.line_to(16., 11.);
    c.close_path();
    c.set_source_rgb(1., 1., 1.);
    c.set_line_width(8.);
    c.set_line_join(cairo::LineJoin::Round);
    c.stroke_preserve()?;
    c.fill()?;

    // Sun halo
    c.new_path();
    c.arc(0., -7., 6., PI, TAU);
    c.set_source_rgb(1., 1., 1.);
    c.set_line_width(7.);
    c.stroke_preserve()?;
    c.fill()?;

    // Black open book outline + spine
    c.new_path();
    c.move_to(0., 14.);
    c.line_to(-16., 11.);
    c.line_to(-16., -5.);
    c.line_to(0., -2.);
    c.line_to(16., -5.);
    c.line_to(16., 11.);
    c.close_path();
    c.move_to(0., -2.);
    c.line_to(0., 14.);
    c.set_source_rgb(0., 0., 0.);
    c.set_line_width(3.5);
    c.stroke()?;

    // Rising sun & rays
    c.new_path();
    c.arc(0., -7., 5., PI, TAU);
    c.fill()?;
    c.set_line_width(3.);
    for (dx, dy) in [(-0.75, -0.66), (0., -1.), (0.75, -0.66)] {
        c.move_to(8.5 * dx, -7. + 8.5 * dy);
        c.line_to(13. * dx, -7. + 13. * dy);
    }
    c.stroke()?;
    c.restore()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::verse_by_dawn::{NextReading, ReadingPlan, Verse};
    use cairo::{Format, ImageSurface};

    fn sample_daily() -> DailyResponse {
        DailyResponse {
            date: "2026-12-27".into(),
            label: "December 27, 2026".into(),
            verse: Verse {
                date: "2026-12-27".into(),
                reference: "Psalms 46:10".into(),
                text: "Be still, and know that I am God. I will be exalted among the nations. I will be exalted in the earth.".into(),
                reflection: "Pause and breathe.".into(),
                translation: "WEBC".into(),
                url: "/verse/2026-12-27".into(),
                image_url: String::new(),
                related: Vec::new(),
            },
            plans: vec![ReadingPlan {
                id: "john".into(),
                title: "The Gospel of John".into(),
                description: String::new(),
                days: 21,
                completed: 1,
                total: 21,
                complete: false,
                completed_today: true,
                completed_today_count: 1,
                current_day: 2,
                next_reading: Some(NextReading {
                    number: 2,
                    references: "John 2".into(),
                    url: None,
                }),
            }],
        }
    }

    #[test]
    fn wraps_long_scripture_and_adds_ellipsis_when_truncated() {
        let lines = wrap_lines(
            "For God so loved the world, that he gave his only born Son, that whoever believes in him should not perish, but have eternal life.",
            30,
            3,
        );
        assert_eq!(lines.len(), 3);
        assert!(lines[2].ends_with('…'));
        assert!(lines.iter().all(|l| l.chars().count() <= 30));
    }

    #[test]
    fn renders_all_widget_states_and_modal_in_light_and_dark() {
        let fonts = Fonts::load().unwrap();
        let mut m = Module::default();
        m.toggle();
        m.update(SLIDE);

        for state in [
            State::Unconfigured,
            State::Loading,
            State::Error("Invalid Verse by Dawn token".into()),
            State::Loaded(sample_daily()),
        ] {
            match state {
                State::Loaded(d) => m.set_data(d),
                State::Error(e) => m.set_error(e),
                State::Loading => m.set_loading(),
                State::Unconfigured => m.set_unconfigured(),
            }
            for dark in [false, true] {
                let image = ImageSurface::create(Format::ARgb32, 800, 480).unwrap();
                let c = Context::new(&image).unwrap();
                m.draw_panel_at(&c, &fonts, dark, m.panel_bounds(None))
                    .unwrap();
            }
        }

        // Tap loaded card opens modal; tap close dismisses it.
        let bounds = m.panel_bounds(None);
        assert!(m.tap_panel_in(bounds, bounds.0 + 20, bounds.1 + 20));
        m.release_in(bounds, bounds.0 + 20, bounds.1 + 20);
        assert!(m.modal());
        m.update(SLIDE + POP);
        let image = ImageSurface::create(Format::ARgb32, 800, 480).unwrap();
        let c = Context::new(&image).unwrap();
        m.draw_modal(&c, &fonts).unwrap();

        m.tap_modal(WINDOW.0 + CLOSE.0 + 10, WINDOW.1 + CLOSE.1 + 10);
        m.update(SLIDE + POP * 2);
        assert!(!m.modal());
    }

    #[test]
    fn tapping_error_card_requests_retry() {
        let mut m = Module::default();
        m.toggle();
        m.update(SLIDE);
        m.set_error("Verse by Dawn unavailable");
        let bounds = m.panel_bounds(None);
        assert!(m.tap_panel_in(bounds, bounds.0 + 20, bounds.1 + 20));
        m.release_in(bounds, bounds.0 + 20, bounds.1 + 20);
        assert!(m.take_retry());
        assert_eq!(m.state, State::Loading);
    }
}
