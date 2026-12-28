use super::*;
use crate::dashboard::ui::Fonts;
use cairo::Context;
type Result = std::result::Result<(), cairo::Error>;

fn fill(c: &Context, Rect(x, y, w, h): Rect, gray: f64) -> Result {
    c.set_source_rgb(gray, gray, gray);
    c.rectangle(x.into(), y.into(), w.into(), h.into());
    c.fill()
}
fn paper(c: &Context, r: Rect) -> Result {
    fill(c, r, 0.)?;
    fill(c, Rect(r.0 + 1, r.1 + 1, r.2 - 2, r.3 - 2), 1.)
}
fn short(s: &str, n: usize) -> String {
    let clean = s.replace(['\n', '\r', '\0'], " ");
    if clean.chars().count() > n {
        clean.chars().take(n - 1).chain(['…']).collect()
    } else {
        clean
    }
}
fn text(c: &Context, x: i32, y: i32, s: &str, gray: f64) -> Result {
    c.set_source_rgb(gray, gray, gray);
    c.move_to(x.into(), y.into());
    c.show_text(s)
}
fn mono(c: &Context, f: &Fonts) {
    c.set_font_face(&f.secondary);
    c.set_font_size(16.)
}
fn button(c: &Context, f: &Fonts, r: Rect, s: &str, active: bool) -> Result {
    if active {
        fill(c, r, 0.)?
    } else {
        paper(c, r)?
    }
    mono(c, f);
    c.set_font_size(20.);
    let label = short(s, (r.2 as usize - 12) / 12);
    let w = c.text_extents(&label)?.x_advance() as i32;
    text(
        c,
        r.0 + (r.2 - w) / 2,
        r.1 + r.3 / 2 + 7,
        &label,
        if active { 1. } else { 0. },
    )
}

// Two-pixel steps keep the different expressions legible at arm's length.
fn robot(c: &Context, state: Option<State>) -> Result {
    let body = [
        Rect(22, 4, 4, 10),
        Rect(20, 2, 8, 6),
        Rect(2, 22, 44, 12),
        Rect(6, 16, 36, 22),
        Rect(10, 12, 28, 30),
    ];
    for Rect(x, y, w, h) in body {
        fill(c, Rect(x - 2, y - 2, w + 4, h + 4), 1.)?
    }
    let accents: &[Rect] = match state {
        Some(State::Working) => &[Rect(0, 12, 6, 2), Rect(4, 8, 6, 2), Rect(8, 4, 6, 2)],
        Some(State::Input) => &[
            Rect(34, 2, 10, 4),
            Rect(42, 6, 4, 4),
            Rect(38, 10, 6, 4),
            Rect(38, 16, 4, 2),
        ],
        Some(State::Pr) => &[Rect(32, 4, 14, 2), Rect(38, 0, 2, 12), Rect(44, 10, 4, 4)],
        Some(State::Idle) | None => &[],
    };
    for &Rect(x, y, w, h) in accents {
        fill(c, Rect(x - 2, y - 2, w + 4, h + 4), 1.)?
    }
    for r in body.into_iter().chain(accents.iter().copied()) {
        fill(c, r, 0.)?
    }
    fill(c, Rect(10, 18, 28, 18), 1.)?;
    fill(c, Rect(14, 16, 20, 22), 1.)?;
    match state {
        Some(State::Working) => {
            for x in [14, 26] {
                fill(c, Rect(x, 22, 4, 4), 0.)?;
                fill(c, Rect(x + 4, 24, 4, 4), 0.)?;
            }
            fill(c, Rect(20, 32, 8, 2), 0.)?;
        }
        Some(State::Input) => {
            fill(c, Rect(14, 22, 4, 6), 0.)?;
            fill(c, Rect(26, 20, 6, 8), 0.)?;
            fill(c, Rect(20, 30, 6, 6), 0.)?;
        }
        _ => {
            fill(c, Rect(14, 22, 4, 6), 0.)?;
            fill(
                c,
                Rect(
                    28,
                    22,
                    if state.is_some() { 6 } else { 4 },
                    if state.is_some() { 2 } else { 6 },
                ),
                0.,
            )?;
            for r in [Rect(18, 30, 2, 2), Rect(20, 32, 8, 2), Rect(28, 30, 2, 2)] {
                fill(c, r, 0.)?
            }
        }
    }
    Ok(())
}
pub fn icon(c: &Context) -> Result {
    c.translate(0., 2.);
    robot(c, None)
}
fn metadata(s: &Session) -> String {
    let status = match s.state {
        State::Input => "Needs input",
        State::Working => "Working",
        State::Pr => "PR",
        State::Idle => "Idle",
    };
    let label = if let Some(n) = s.pr {
        format!("{status} #{n}")
    } else {
        status.into()
    };
    format!(
        "{} · {}",
        label,
        short(&s.device, 30usize.saturating_sub(label.len() + 3).max(2))
    )
}

pub(super) fn lines(chat: &Chat) -> Vec<(String, String)> {
    let mut lines = vec![];
    let mut append = |who: &str, body: &str| {
        let mut author = who.to_owned();
        for paragraph in body.replace('\0', "").lines() {
            let mut rest = paragraph.trim();
            if rest.is_empty() {
                lines.push((String::new(), String::new()))
            }
            while !rest.is_empty() {
                let end = rest
                    .char_indices()
                    .nth(54)
                    .map(|(i, _)| rest[..i].rfind(' ').unwrap_or(i))
                    .unwrap_or(rest.len());
                lines.push((std::mem::take(&mut author), rest[..end].into()));
                rest = rest[end..].trim_start();
            }
        }
        lines.push((String::new(), String::new()));
    };
    for (user, message) in &chat.messages {
        append(if *user { "You" } else { "Agent" }, message)
    }
    if let Some(q) = &chat.question {
        append("Question", &q.prompt)
    }
    lines.pop();
    lines
}
impl Module {
    #[cfg(test)]
    pub fn draw_panel(&self, c: &Context, f: &Fonts, dark: bool) -> Result {
        self.draw_panel_at(c, f, dark, self.panel())
    }
    pub fn draw_panel_at(&self, c: &Context, f: &Fonts, dark: bool, bounds: Rect) -> Result {
        if self.slide.is_zero() {
            return Ok(());
        }
        if self.list_max() > 0 {
            let h = (bounds.3 * bounds.3 / self.content_height()).max(16);
            let y = bounds.1 + (bounds.3 - h) * self.list_offset / self.list_max();
            fill(
                c,
                Rect(bounds.0 + bounds.2 + 6, y, 3, h),
                if dark { 0.86 } else { 0.33 },
            )?;
        }
        bounds.draw(c, || self.draw_panel_local(c, f, dark, bounds.2))
    }
    pub fn draw_panel_local(&self, c: &Context, f: &Fonts, dark: bool, width: i32) -> Result {
        mono(c, f);
        // A narrow contrasting contour keeps the pond visible between letters.
        let label = |right: i32, y: i32, s: &str, secondary: bool| {
            let ink = match (dark, secondary) {
                (true, true) => 0.93,
                (true, false) => 1.,
                (false, true) => 0.12,
                (false, false) => 0.,
            };
            let edge = if dark { 0. } else { 1. };
            let extents = c.text_extents(s)?;
            c.move_to(
                right as f64 - extents.x_bearing() - extents.width(),
                y.into(),
            );
            c.text_path(s);
            c.set_line_join(cairo::LineJoin::Round);
            c.set_line_width(2.5);
            c.set_source_rgba(edge, edge, edge, 0.84);
            c.stroke_preserve()?;
            c.set_source_rgb(ink, ink, ink);
            c.fill()
        };
        if let Some(rows) = &self.sessions {
            let mut widest = 0.;
            for s in rows {
                for line in [short(&s.title, 31), metadata(s)] {
                    widest = f64::max(widest, c.text_extents(&line)?.x_advance());
                }
            }
            let x = (width - 60 - widest as i32).max(0);
            let top = (self.list_offset / ROW) as usize;
            for (i, s) in rows.iter().enumerate().skip(top).take(5) {
                let y = i as i32 * ROW - self.list_offset;
                if i > 0 {
                    fill(
                        c,
                        Rect(x + 56, y - GAP / 2, width - x - 56, 1),
                        if dark { 0.86 } else { 0.75 },
                    )?;
                }
                if self
                    .pressed
                    .as_ref()
                    .is_some_and(|(pressed, _, _)| pressed == s)
                {
                    fill(c, Rect(x - 4, y, 4, 48), if dark { 1. } else { 0. })?;
                }
                Rect(x, y, 48, 48).draw(c, || {
                    c.translate(0., 2.);
                    robot(c, Some(s.state))
                })?;
                label(width - 1, y + 19, &short(&s.title, 31), false)?;
                label(width - 1, y + 41, &metadata(s), true)?;
            }
        }
        if self.count() == 0 {
            label(
                width - 1,
                32,
                if self.list_failed {
                    "T3 unavailable · TAP TO RETRY"
                } else if self.sessions.is_none() {
                    "Checking T3…"
                } else {
                    "No active sessions"
                },
                false,
            )?;
        }
        Ok(())
    }
    pub fn draw_modal(&self, c: &Context, f: &Fonts) -> Result {
        if !self.modal() {
            return Ok(());
        }
        let t = self.pop.as_secs_f64() / POP.as_secs_f64();
        // Unfold across the tapped row, then spring vertically into place.
        let width = 1. - (1. - (t * 1.6).min(1.)).powi(3);
        let u = ((t - 0.12) / 0.88).max(0.) - 1.;
        let height = 1. + 2.6 * u.powi(3) + 1.6 * u.powi(2);
        c.set_source_rgba(1., 1., 1., 0.68 * t);
        c.paint()?;
        c.save()?;
        let ox = if self.origin_x == 0 {
            536.
        } else {
            self.origin_x as f64
        };
        c.translate(
            ox + (400. - ox) * width,
            self.origin as f64 + (240. - self.origin as f64) * height,
        );
        c.scale(0.5 + width * 0.5, 0.12 + height * 0.88);
        c.translate(-336., -208.);
        Rect(0, 0, 672, 416).draw(c, || {
            paper(c, Rect(0, 0, 672, 416))?;
            if self.setup != Some(Setup::Installing) {
                c.set_source_rgb(0., 0., 0.);
                c.set_line_width(3.);
                c.move_to(626., 22.);
                c.line_to(646., 42.);
                c.move_to(646., 22.);
                c.line_to(626., 42.);
                c.stroke()?;
            }
            if let Some(stage) = &self.setup {
                Rect(288, 32, 96, 96).draw(c, || {
                    c.scale(2., 2.);
                    robot(c, None)
                })?;
                c.set_font_face(&f.primary);
                c.set_font_size(48.);
                let (title, label) = match stage {
                    Setup::Installed => ("T3 Code installed", "DONE"),
                    Setup::Failed => ("Install failed", "RETRY"),
                    Setup::Missing => ("Install T3 Code", "INSTALL T3"),
                    Setup::Installing => ("Installing T3 Code…", "INSTALLING…"),
                };
                text(
                    c,
                    336 - c.text_extents(title)?.x_advance() as i32 / 2,
                    172,
                    title,
                    0.,
                )?;
                mono(c, f);
                for (i, line) in [
                    "T3 Code runs on this device.",
                    "After installation, run t3 connect in a terminal",
                    "and sign in with T3 Connect.",
                ]
                .iter()
                .enumerate()
                {
                    text(
                        c,
                        336 - c.text_extents(line)?.x_advance() as i32 / 2,
                        216 + i as i32 * 24,
                        line,
                        0.33,
                    )?;
                }
                return button(c, f, INSTALL, label, true);
            }
            let Some(s) = &self.selected else {
                return Ok(());
            };
            Rect(12, 12, 48, 48).draw(c, || robot(c, Some(s.state)))?;
            mono(c, f);
            c.set_font_size(20.);
            text(c, 72, 31, &short(&s.title, 43), 0.)?;
            mono(c, f);
            text(c, 72, 55, &metadata(s), 0.33)?;
            fill(c, Rect(16, 68, 640, 1), 0.75)?;
            if self.editing {
                let start = self.draft.chars().count().saturating_sub(60);
                text(
                    c,
                    20,
                    104,
                    &format!("{}_", self.draft.chars().skip(start).collect::<String>()),
                    0.,
                )?;
                for (rect, key) in self.keys() {
                    button(
                        c,
                        f,
                        rect,
                        &key.to_uppercase(),
                        self.choosing() && rect.1 < 296 && self.draft == key,
                    )?;
                }
                button(c, f, CANCEL, "BACK", false)?;
                button(
                    c,
                    f,
                    ANSWER,
                    if self.sending {
                        "SENDING…"
                    } else {
                        "SEND ANSWER"
                    },
                    !self.draft.trim().is_empty(),
                )?;
                mono(c, f);
                return text(c, 168, 382, self.error.unwrap_or(""), 0.33);
            }
            let height = if self.question().is_some() { 264 } else { 328 };
            Rect(16, 76, 640, height).draw(c, || {
                if self.lines.is_empty() {
                    return text(
                        c,
                        4,
                        32,
                        if self.chat.is_some() {
                            "No messages"
                        } else if self.busy || self.next.is_zero() {
                            "Reading session…"
                        } else {
                            "Chat unavailable · Retrying…"
                        },
                        0.33,
                    );
                }
                let offset = self.max_scroll() - self.scroll;
                for (i, (who, line)) in self
                    .lines
                    .iter()
                    .enumerate()
                    .skip((offset / 24) as usize)
                    .take(16)
                {
                    let y = 24 + i as i32 * 24 - offset;
                    text(c, 4, y, who, 0.33)?;
                    text(c, 96, y, line, 0.)?;
                }
                if self.max_scroll() > 0 {
                    let h = (height * height / (height + self.max_scroll())).max(16);
                    fill(
                        c,
                        Rect(
                            636,
                            ((height - h) as i64 * offset as i64 / self.max_scroll() as i64) as i32,
                            4,
                            h,
                        ),
                        0.33,
                    )?;
                }
                Ok(())
            })?;
            if self.question().is_some() {
                text(c, 20, 382, "Waiting for your answer", 0.33)?;
                button(c, f, ANSWER, "ANSWER", true)?;
            }
            Ok(())
        })?;
        c.restore()
    }
}
