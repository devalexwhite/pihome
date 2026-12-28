use super::{art::ink, *};
use crate::dashboard::ui::{self, Fonts};
use cairo::Context;
use std::f64::consts::{PI, TAU};

type Result = std::result::Result<(), cairo::Error>;

fn label(c: &Context, face: &cairo::FontFace, size: f64, x: i32, y: i32, text: &str) -> Result {
    c.set_font_face(face);
    c.set_font_size(size);
    c.move_to(
        (x as f64 - c.text_extents(text)?.x_advance() / 2.).round(),
        y.into(),
    );
    c.show_text(text)
}

fn fill(c: &Context, Rect(x, y, w, h): Rect, gray: f64) -> Result {
    ink(c, gray);
    c.rectangle(x.into(), y.into(), w.into(), h.into());
    c.fill()
}

fn outline(c: &Context, Rect(x, y, w, h): Rect, width: i32) -> Result {
    let inset = width as f64 * 0.5;
    c.set_line_width(width.into());
    c.rectangle(
        x as f64 + inset,
        y as f64 + inset,
        (w - width).into(),
        (h - width).into(),
    );
    c.stroke()
}

fn ease(t: f64) -> f64 {
    1. - (1. - t.clamp(0., 1.)).powi(3)
}

fn lerp(a: i32, b: i32, t: f64) -> i32 {
    a + ((b - a) as f64 * t).round() as i32
}

fn button(c: &Context, f: &Fonts, r: Rect, title: &str, primary: bool) -> Result {
    if primary {
        fill(c, r, 0.)?;
    }
    ink(c, if primary { 1. } else { 0. });
    label(c, &f.secondary, 19., r.0 + r.2 / 2, r.1 + 31, title)
}

impl Drag {
    fn position(self, r: &mut Rect) {
        r.0 += self.pointer.x - self.origin.x;
        r.1 += self.pointer.y - self.origin.y;
    }

    // All cards in a run pivot together at the grab point. Freeze the
    // phase on release and ease the same transform out during the flight.
    fn transform(self, c: &Context, at: Duration, remaining: f64) {
        let (lift, angle) = widgets::wiggle(at - self.started, 0.13);
        let x = f64::from(self.pointer.x);
        let y = f64::from(self.pointer.y);
        let scale = 1. + 0.08 * lift * remaining;
        c.translate(x, y - 8. * lift * remaining);
        c.rotate(angle * remaining);
        c.scale(scale, scale);
        c.translate(-x, -y);
    }
}

impl Module {
    fn card(
        &self,
        c: &Context,
        f: &Fonts,
        r: Rect,
        card: Card,
        selected: bool,
        spacing: i32,
    ) -> Result {
        let Rect(x, y, w, h) = r;
        let face = if selected {
            0.
        } else if self.prefs.shade && card.red() {
            0.82
        } else {
            1.
        };
        let color = if selected { 1. } else { 0. };
        c.set_source_rgba(
            face,
            face,
            face,
            if self.prefs.blend && !selected {
                0.82
            } else {
                1.
            },
        );
        c.rectangle(x.into(), y.into(), w.into(), h.into());
        c.fill()?;
        ink(c, 0.);
        outline(c, r, 1)?;
        ink(c, color);
        if selected {
            outline(c, Rect(x + 2, y + 2, w - 4, h - 4), 1)?;
        }
        let rank = [
            "A", "2", "3", "4", "5", "6", "7", "8", "9", "10", "J", "Q", "K",
        ][card.rank() as usize - 1];
        c.save()?;
        c.translate(x.into(), y.into());
        c.scale(1., spacing.min(20) as f64 / 20.);
        label(c, &f.primary, 24., w / 2 - 9, 17, rank)?;
        art::suit(c, card.suit(), w / 2 + 10, 10, 1)?;
        c.restore()?;
        if spacing >= h {
            if card.rank() > 10 {
                art::court(c, card.rank(), x + w / 2, y + (h + 18) / 2)?;
            } else {
                art::suit(
                    c,
                    card.suit(),
                    x + w / 2,
                    y + (h + 18) / 2,
                    if card.rank() == 1 { 3 } else { 2 },
                )?;
            }
        }
        Ok(())
    }

    fn cards(&self, c: &Context, f: &Fonts) -> Result {
        let board = &self.game.board;
        let drag = self.pressed.as_ref().and_then(|p| p.drag);
        let hovering = drag.and_then(|d| Self::target(d.pointer));
        let selection = ease((self.now - self.selected_at).as_secs_f64() / 0.14);
        let dest = |i| self.selected.is_some_and(|p| board.legal(p, i));
        for (pile, pile_cards) in board.0.iter().enumerate() {
            if pile < CELLS && board.won() && self.motion.is_none() {
                continue;
            }
            let Rect(x, y, w, h) = slot(pile);
            if pile < HOMES {
                c.set_dash(&[4., 3.], 0.);
                ink(c, 0.38);
            } else {
                ink(c, 0.28);
            }
            outline(c, slot(pile), 1)?;
            c.set_dash(&[], 0.);
            if pile >= HOMES {
                art::suit(c, pile - HOMES, x + w / 2, y + h / 2, 2)?;
            }
            if dest(pile) && pile_cards.is_empty() {
                ink(c, 0.);
                if hovering == Some(pile) {
                    outline(c, slot(pile), 3)?;
                }
                c.arc(
                    (x + w / 2).into(),
                    (y + h / 2).into(),
                    5. * selection,
                    0.,
                    TAU,
                );
                c.fill()?;
            }
        }
        // Index the previous geometry by card, including the cards now home.
        // This also animates the fan compressing and the whole turn unwinding.
        let mut from = [None; 52];
        let mut t = 1.;
        if let Some(m) = &self.motion {
            t = ease((self.now - m.start).div_duration_f64(FLY));
            for (pile, cards) in m.before.0.iter().enumerate() {
                for (row, card) in cards.iter().enumerate() {
                    let mut r = card_rect(&m.before, pile, row);
                    let held = m.dragged.and_then(|(pick, drag)| {
                        (pick.pile == pile && row + pick.count >= cards.len()).then_some(drag)
                    });
                    if let Some(drag) = held {
                        drag.position(&mut r);
                    }
                    from[card.0 as usize] = Some((r, held));
                }
            }
        }
        let mut moving = vec![];
        for (pile, cards) in board.0.iter().enumerate() {
            for (row, &card) in cards.iter().enumerate() {
                let selected = self
                    .selected
                    .is_some_and(|p| p.pile == pile && row + p.count >= cards.len());
                let last = row + 1 == cards.len();
                let mut r = card_rect(board, pile, row);
                let exposed = self
                    .selected
                    .is_some_and(|p| p.pile == pile && row + 1 + p.count == cards.len());
                let spacing = if last || exposed {
                    r.3
                } else {
                    step(cards.len())
                };
                if let Some((a, held)) = from[card.0 as usize] {
                    if held.is_some() || a.0 != r.0 || a.1 != r.1 {
                        r = Rect(
                            lerp(a.0, r.0, t),
                            lerp(a.1, r.1, t) - (6. * (PI * t).sin()) as i32,
                            lerp(a.2, r.2, t),
                            lerp(a.3, r.3, t),
                        );
                        moving.push((r, card, false, spacing, held));
                        continue;
                    }
                }
                if selected {
                    if let Some(drag) = drag {
                        drag.position(&mut r);
                    } else {
                        r.1 -= (2. * selection) as i32;
                    }
                    moving.push((r, card, true, spacing, drag));
                    continue;
                }
                if let Some(start) = self.reset {
                    let u = ease(
                        ((self.now - start).div_duration_f64(SLIDE) * 2. - pile as f64 / 8.)
                            .max(0.),
                    );
                    r.1 = lerp(TABLE - 14, r.1, u);
                }
                if last || pile < HOMES || self.motion.is_some() {
                    self.card(c, f, r, card, self.find_rank == Some(card.rank()), spacing)?;
                    if last && dest(pile) {
                        ink(c, 0.);
                        outline(
                            c,
                            Rect(r.0 - 2, r.1 - 2, r.2 + 4, r.3 + 4),
                            if hovering == Some(pile) {
                                5
                            } else {
                                1 + (2. * selection).round() as i32
                            },
                        )?;
                    }
                }
            }
        }
        for (r, card, selected, spacing, held) in moving {
            c.save()?;
            if let Some(drag) = held {
                let (at, remaining) = self
                    .motion
                    .as_ref()
                    .map_or((self.now, 1.), |m| (m.start, 1. - t));
                drag.transform(c, at, remaining);
            }
            self.card(c, f, r, card, selected, spacing)?;
            c.restore()?;
        }
        Ok(())
    }

    fn footer(&self, c: &Context, f: &Fonts) -> Result {
        let saved = &self.game.saved;
        let dx = if self.prefs.left { 88 } else { 0 };
        fill(c, Rect(12, 266, 416, 1), 0.38)?;
        ink(c, 0.);
        label(c, &f.primary, 30., 56 + dx, 296, "FreeCell")?;
        c.set_font_face(&f.secondary);
        c.set_font_size(15.);
        c.move_to((108 + dx).into(), 295.);
        c.show_text(&format!("#{}", saved.number))?;
        let choices = self.prefs.warnings.then(|| self.game.board.choices());
        let status = if self.save_error {
            "Not saved".into()
        } else if self.game.board.won() {
            "You won!".into()
        } else if choices == Some(0) {
            "No moves".into()
        } else if choices == Some(1) {
            "One move".into()
        } else if self.game.moves() == 1 {
            "1 move".into()
        } else {
            format!("{} moves", self.game.moves())
        };
        label(c, &f.secondary, 15., 264 + dx, 295, &status)?;
        let r = self.undo_rect();
        c.save()?;
        let dip = self.undo_at.map_or(0., |at| {
            3. * (1. - ease((self.now - at).as_secs_f64() / 0.25))
        });
        c.translate(r.0.into(), dip);
        ink(c, if self.can_undo() { 0. } else { 0.42 });
        c.set_line_width(2.);
        c.move_to(20., 281.);
        c.line_to(14., 287.);
        c.line_to(20., 293.);
        c.move_to(14., 287.);
        c.line_to(25., 287.);
        c.curve_to(31., 287., 31., 297., 25., 297.);
        c.line_to(22., 297.);
        c.stroke()?;
        label(c, &f.secondary, 17., 60, 296, "UNDO")?;
        c.restore()
    }

    fn popup(&self, c: &Context, f: &Fonts) -> Result {
        let t = self.menu.progress();
        c.save()?;
        c.push_group();
        c.translate(0., self.menu_offset().into());
        let r = Rect(
            60,
            64,
            320,
            if matches!(self.page, Menu::Number(_)) {
                216
            } else {
                184
            },
        );
        fill(c, r, 1.)?;
        ink(c, 0.);
        outline(c, r, 2)?;
        let s = &self.game.saved;
        match self.page {
            Menu::Actions => {
                let zoom = if self.zoom.opening {
                    "RESTORE"
                } else {
                    "MAXIMIZE"
                };
                for (i, title) in [zoom, "RESTART", "NEW DEAL", "DEAL #"]
                    .into_iter()
                    .enumerate()
                {
                    button(c, f, ACTIONS[i], title, i == 0)?;
                }
                fill(c, Rect(76, 204, 288, 1), 0.65)?;
                ink(c, 0.);
                let wins = s.wins.saturating_add(self.game.board.won() as u32);
                label(
                    c,
                    &f.secondary,
                    16.,
                    220,
                    231,
                    &format!("Won {}    Lost {}", wins, s.losses),
                )?;
            }
            Menu::Confirm(n) => {
                let title = if n == s.number {
                    "Restart this deal?"
                } else {
                    "Leave this deal?"
                };
                label(c, &f.primary, 32., 220, 102, title)?;
                let detail = if n == s.number {
                    "Your moves will be cleared."
                } else {
                    "This counts as a loss."
                };
                label(c, &f.secondary, 15., 220, 130, detail)?;
                button(c, f, ACTIONS[2], "CANCEL", false)?;
                button(
                    c,
                    f,
                    ACTIONS[3],
                    if n == s.number { "RESTART" } else { "DEAL" },
                    true,
                )?;
            }
            Menu::Number(n) => {
                label(
                    c,
                    &f.secondary,
                    17.,
                    220,
                    94,
                    &if n == 0 {
                        format!("Choose 1 to {}", MAX_DEAL)
                    } else {
                        format!("Deal #{}", n)
                    },
                )?;
                for i in 0..10 {
                    let r = digit(i);
                    outline(c, r, 1)?;
                    button(c, f, r, &((i + 1) % 10).to_string(), false)?;
                }
                button(c, f, BACK, "ERASE", false)?;
                button(c, f, DEAL, "DEAL", true)?;
            }
        }
        c.pop_group_to_source()?;
        c.paint_with_alpha(t)?;
        c.restore()
    }

    pub fn draw(&self, c: &Context, f: &Fonts) -> Result {
        ui::dithered_paper(c, 0.52)?;
        c.scale(self.scale(), self.scale());
        ink(c, 0.);
        outline(c, Rect(0, 0, SIZE.0, SIZE.1), 1)?;
        let gaze = self
            .selected
            .map_or(0, |p| if slot(p.pile).0 < 220 { -1 } else { 1 });
        let jump = self.motion.as_ref().map_or(0, |m| {
            (2. * (PI * (self.now - m.start).div_duration_f64(FLY)).sin()).round() as i32
        });
        let won = self.game.board.won();
        art::clover(
            c,
            self.now,
            gaze,
            jump,
            self.miss.is_some(),
            won || jump > 0 && self.miss.is_none(),
            self.menu.opening,
        )?;
        self.footer(c, f)?;
        self.cards(c, f)?;
        if won && self.motion.is_none() {
            ink(c, 0.);
            label(c, &f.primary, 52., 220, 160, "You won!")?;
            label(c, &f.secondary, 16., 220, 194, "Tap Clover for a new deal")?;
        }
        if self.menu.progress() > 0. {
            self.popup(c, f)?;
        }
        Ok(())
    }
}
