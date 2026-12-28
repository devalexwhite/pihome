use super::*;
use crate::dashboard::ui::Fonts;
use cairo::Context;
use std::f64::consts::{PI, TAU};

type Result = std::result::Result<(), cairo::Error>;

fn fill(c: &Context, Rect(x, y, w, h): Rect, ink: f64) -> Result {
    c.set_source_rgb(ink, ink, ink);
    c.rectangle(x.into(), y.into(), w.into(), h.into());
    c.fill()
}

fn label(
    c: &Context,
    font: &cairo::FontFace,
    size: f64,
    x: f64,
    y: f64,
    text: &str,
    ink: f64,
) -> Result {
    c.set_source_rgb(ink, ink, ink);
    c.set_font_face(font);
    c.set_font_size(size);
    c.move_to((x - c.text_extents(text)?.x_advance() / 2.).round(), y);
    c.show_text(text)
}

fn ease(t: f64) -> f64 {
    1. - (1. - t.min(1.)).powi(3)
}

impl Module {
    fn center(&self, sq: Square) -> (f64, f64) {
        let (x, y) = (sq.file(), sq.rank());
        let (col, row) = if self.game.saved.side == Side::White {
            (x, 7 - y)
        } else {
            (7 - x, y)
        };
        (
            f64::from(BOARD.0 + 24 + CELL * i32::from(col)),
            f64::from(BOARD.1 + 24 + CELL * i32::from(row)),
        )
    }

    fn board(&self, c: &Context, f: &Fonts) -> Result {
        c.set_source_rgb(0., 0., 0.);
        c.set_line_width(1.);
        c.rectangle(
            BOARD.0 as f64 - 0.5,
            BOARD.1 as f64 - 0.5,
            (BOARD.2 + 1).into(),
            (BOARD.3 + 1).into(),
        );
        c.stroke()?;
        let selection = ease((self.now - self.selection_at).as_secs_f64() / 0.16);
        let g = &self.game;
        let pos = self.motion.as_ref().map_or(&g.pos, |m| &m.before);
        for row in 0..8 {
            for col in 0..8 {
                let sq = self.square(col, row);
                let (x, y) = self.center(sq);
                if col == 0 {
                    label(
                        c,
                        &f.secondary,
                        14.,
                        10.,
                        y + 5.,
                        &(sq.rank() + 1).to_string(),
                        0.16,
                    )?;
                }
                if row == 7 {
                    label(
                        c,
                        &f.secondary,
                        14.,
                        x,
                        409.,
                        &char::from(b'a' + sq.file()).to_string(),
                        0.16,
                    )?;
                }
                let cell = Rect(x as i32 - 24, y as i32 - 24, CELL, CELL);
                let selected = self.selected == Some(sq);
                let target = self.selected.is_some()
                    && g.legal
                        .iter()
                        .any(|m| Some(m.from()) == self.selected && m.to() == sq);
                let check = pos.in_check() && pos.king_square(pos.side_to_move()) == sq;
                if (row + col) % 2 != 0 {
                    c.set_source_rgba(0., 0., 0., 0.29);
                    c.rectangle(cell.0.into(), cell.1.into(), CELL.into(), CELL.into());
                    c.fill()?;
                }
                if selected || check || target && pos.piece_on(sq).is_some() {
                    let pad = if check {
                        0
                    } else {
                        ((1. - selection) * 15.) as i32
                    };
                    fill(
                        c,
                        Rect(cell.0 + pad, cell.1 + pad, 48 - pad * 2, 48 - pad * 2),
                        0.,
                    )?;
                    fill(
                        c,
                        Rect(
                            cell.0 + pad + 3,
                            cell.1 + pad + 3,
                            42 - pad * 2,
                            42 - pad * 2,
                        ),
                        1.,
                    )?;
                } else if target {
                    c.set_source_rgb(0., 0., 0.);
                    c.arc(x, y, 6. * selection, 0., TAU);
                    c.fill()?;
                } else if g.last.is_some_and(|m| m.from() == sq || m.to() == sq) {
                    for dx in [-1., 1.] {
                        for dy in [-1., 1.] {
                            c.move_to(x + dx * 13., y + dy * 21.);
                            c.line_to(x + dx * 21., y + dy * 21.);
                            c.line_to(x + dx * 21., y + dy * 13.);
                        }
                    }
                    c.set_source_rgb(0., 0., 0.);
                    c.set_line_width(2.);
                    c.stroke()?;
                }
            }
        }
        let motion = self.motion.as_ref().map(|m| {
            let t = (self.now - m.start).as_secs_f64() / MOVE_TIME.as_secs_f64();
            (g.last.unwrap(), ease(t), (PI * t).sin())
        });
        for i in 0..64 {
            let sq = Square::new(i);
            let Some((side, kind)) = pos.piece_on(sq) else {
                continue;
            };
            if self.selected == Some(sq) {
                continue;
            }
            let (x, y) = self.center(sq);
            let mut scale = 2.;
            if let Some((mv, t, _)) = motion {
                if mv.from() == sq {
                    continue;
                }
                if mv.is_castle()
                    && kind == Piece::Rook
                    && side == pos.side_to_move()
                    && g.pos.piece_on(sq).is_none()
                {
                    let end = Square::from_file_rank(if sq.file() == 0 { 3 } else { 5 }, sq.rank());
                    art::piece(c, kind, side, x + (self.center(end).0 - x) * t, y, scale)?;
                    continue;
                }
                if side != pos.side_to_move() && g.pos.piece_on(sq) != Some((side, kind)) {
                    scale *= 1. - t;
                }
            } else if let Some(start) = self.reset_at {
                let t = (self.now - start).as_secs_f64() / SLIDE.as_secs_f64();
                scale *= ease((2. * t - f64::from(sq.file()) / 8.).max(0.));
            }
            if scale > 0.02 {
                art::piece(c, kind, side, x, y, scale)?;
            }
        }
        if let Some((mv, t, lift)) = motion {
            let (x, y) = self
                .motion
                .as_ref()
                .and_then(|m| m.dragged_from)
                .map_or_else(|| self.center(mv.from()), |p| (p.x as f64, p.y as f64));
            let (tx, ty) = self.center(mv.to());
            let (side, piece) = pos.piece_on(mv.from()).unwrap();
            art::piece(
                c,
                piece,
                side,
                x + (tx - x) * t,
                y + (ty - y) * t - 6. * lift,
                2. + 0.2 * lift,
            )?;
        }
        if let Some(sq) = self.selected {
            let (x, y) = self.center(sq);
            let (side, piece) = pos.piece_on(sq).unwrap();
            if let Some((point, start)) = self.dragging() {
                let (lift, angle) = widgets::wiggle(self.now - start, 0.14);
                c.save()?;
                c.translate(point.x.into(), f64::from(point.y) - 8. * lift);
                c.rotate(angle);
                art::piece(c, piece, side, 0., 0., 2.12 + 0.36 * lift)?;
                c.restore()?;
            } else {
                let (x, y) = self.returning.map_or((x, y), |(point, start)| {
                    let remaining = 1. - ease((self.now - start).as_secs_f64() / 0.18);
                    (
                        x + (f64::from(point.x) - x) * remaining,
                        y + (f64::from(point.y) - y - 6.) * remaining,
                    )
                });
                art::piece(c, piece, side, x, y - 2. * selection, 2. + 0.12 * selection)?;
            }
        }
        Ok(())
    }

    fn status(&self) -> (&'static str, String) {
        let g = &self.game;
        if self.engine_error {
            return ("Retry", "Tap here".into());
        }
        if let Some(outcome) = &g.outcome {
            return match outcome {
                Outcome::Mate => (
                    if g.human() { "Pip wins" } else { "You win" },
                    "Checkmate".into(),
                ),
                Outcome::Draw(reason) => ("Draw", (*reason).into()),
            };
        }
        let title = if g.pos.in_check() {
            "Check!"
        } else if self.motion.is_some() {
            "Moving"
        } else if g.human() {
            "Your turn"
        } else {
            "Thinking"
        };
        let detail = if self.save_error {
            "Not saved".into()
        } else if let Some(m) = g.last {
            format!(
                "{} {} {}",
                m.from(),
                if m.is_capture() { "×" } else { "→" },
                m.to()
            )
        } else {
            "Move 1".into()
        };
        (title, detail)
    }

    pub fn draw(&self, c: &Context, f: &Fonts) -> Result {
        // Paint the checker in device pixels so the landscape comes through
        // at the same pitch as the launcher throughout the zoom.
        crate::dashboard::ui::dithered_paper(c, 0.54)?;
        c.scale(self.scale(), self.scale());
        c.set_source_rgb(0., 0., 0.);
        c.set_line_width(1.);
        c.rectangle(0.5, 0.5, (CANVAS.0 - 1).into(), (CANVAS.1 - 1).into());
        c.stroke()?;
        self.board(c, f)?;
        let center = 466.;
        c.save()?;
        c.translate(center - 45., 21.);
        art::pip(c, self.mood(), self.now)?;
        c.restore()?;
        for x in [496, 504, 512] {
            fill(c, Rect(x, 12, 4, 4), 0.)?;
        }
        label(c, &f.primary, 36., center, 135., "Pip", 0.)?;
        let difficulty = match self.preferences.difficulty {
            Level::Easy => "Easy",
            Level::Medium => "Medium",
            Level::Hard => "Hard",
        };
        label(c, &f.secondary, 16., center, 156., difficulty, 0.16)?;
        for y in [176, 256] {
            fill(c, Rect(422, y, 88, 1), 0.48)?;
        }
        let (title, detail) = self.status();
        label(c, &f.primary, 29., center, 213., title, 0.)?;
        label(c, &f.secondary, 17., center, 236., &detail, 0.16)?;
        let side = self.game.saved.side.color();
        art::piece(c, Piece::Pawn, side, center, 295., 3.)?;
        label(c, &f.primary, 36., center, 361., "You", 0.)?;
        label(
            c,
            &f.secondary,
            16.,
            center,
            383.,
            if side == Color::White {
                "White"
            } else {
                "Black"
            },
            0.16,
        )?;

        if self.promotion.is_some() {
            c.save()?;
            c.translate(0., self.promotion_offset().into());
            fill(c, Rect(54, 146, 316, 122), 0.)?;
            fill(c, Rect(56, 148, 312, 118), 1.)?;
            label(c, &f.primary, 32., 216., 178., "Promote to", 0.)?;
            for (i, piece) in PROMOTIONS.into_iter().enumerate() {
                let r = choice(i);
                fill(c, r, 0.9)?;
                art::piece(c, piece, side, (r.0 + 32).into(), (r.1 + 32).into(), 2.)?;
            }
            c.restore()?;
        }
        if self.menu.progress() > 0. {
            c.save()?;
            let t = self.menu.progress();
            c.translate(0., self.menu_offset().into());
            c.push_group();
            fill(c, Rect(308, 136, 208, 164), 0.)?;
            fill(c, Rect(310, 138, 204, 160), 1.)?;
            fill(c, ZOOM, 0.)?;
            let action = if self.zoom.opening {
                "RESTORE"
            } else {
                "MAXIMIZE"
            };
            for (r, text, ink) in [(ZOOM, action, 1.), (RESTART, "RESTART", 0.)] {
                label(
                    c,
                    &f.secondary,
                    22.,
                    (r.0 + r.2 / 2).into(),
                    (r.1 + 40).into(),
                    text,
                    ink,
                )?;
            }
            c.pop_group_to_source()?;
            c.paint_with_alpha(t)?;
            c.restore()?;
        }
        Ok(())
    }
}
