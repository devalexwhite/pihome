mod art;
mod draw;
pub use art::icon;

use super::{
    ui::Rect,
    widgets::{self, Point},
    Slide, SLIDE,
};
use chess_rs::board::{
    moves::{Move, MoveList},
    types::{Color, Piece, Square},
    Position,
};
use serde::{Deserialize, Serialize};
use std::time::Duration;

// Keep hit testing and drawing in the same 48-unit board coordinates. The
// compact and enlarged views map them to 36 and 52 physical pixels per cell.
const CANVAS: (i32, i32) = (528, 416);
pub const SIZE: (i32, i32) = (CANVAS.0 * 3 / 4, CANVAS.1 * 3 / 4);
const BOARD: Rect = Rect(20, 8, 384, 384);
const CELL: i32 = 48;
const PIP: Rect = Rect(404, 4, 124, 160);
const ZOOM: Rect = Rect(320, 148, 184, 64);
const RESTART: Rect = Rect(320, 224, 184, 64);
const PROMOTIONS: [Piece; 4] = [Piece::Queen, Piece::Rook, Piece::Bishop, Piece::Knight];
const MOVE_TIME: Duration = Duration::from_millis(320);
const THINK_TIME: Duration = Duration::from_millis(900);

fn choice(i: usize) -> Rect {
    Rect(66 + i as i32 * 76, 192, 64, 64)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Easy,
    #[default]
    Medium,
    Hard,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    #[default]
    White,
    Black,
}

impl Side {
    fn color(self) -> Color {
        match self {
            Self::White => Color::White,
            Self::Black => Color::Black,
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preferences {
    pub difficulty: Level,
    pub color: Side,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Saved {
    side: Side,
    moves: Vec<String>,
}

#[derive(Debug, PartialEq)]
enum Outcome {
    Mate,
    Draw(&'static str),
}

struct Game {
    saved: Saved,
    pos: Position,
    legal: MoveList,
    history: Vec<u64>,
    last: Option<Move>,
    outcome: Option<Outcome>,
}

impl Game {
    fn new(side: Side) -> Self {
        let pos = Position::startpos();
        let mut legal = MoveList::new();
        pos.generate_legal(&mut legal);
        Self {
            saved: Saved {
                side,
                moves: vec![],
            },
            pos,
            legal,
            history: vec![],
            last: None,
            outcome: None,
        }
    }

    fn play(&mut self, mv: Move) {
        self.saved.moves.push(mv.to_uci());
        self.history.push(self.pos.hash());
        self.last = Some(mv);
        self.pos.make_move(mv);
        self.pos.generate_legal(&mut self.legal);
        self.outcome = if self.legal.is_empty() {
            Some(if self.pos.in_check() {
                Outcome::Mate
            } else {
                Outcome::Draw("Stalemate")
            })
        } else if self.pos.is_insufficient_material() {
            Some(Outcome::Draw("Material"))
        } else if self.pos.is_fifty_move_draw() {
            Some(Outcome::Draw("50 moves"))
        } else if self
            .history
            .iter()
            .filter(|&&h| h == self.pos.hash())
            .count()
            >= 2
        {
            Some(Outcome::Draw("Repetition"))
        } else {
            None
        };
    }

    fn restore(saved: Saved) -> Option<Self> {
        let mut game = Self::new(saved.side);
        for uci in saved.moves {
            if game.outcome.is_some() {
                return None;
            }
            game.play(game.pos.parse_uci_move(&uci).ok()?);
        }
        Some(game)
    }

    fn human(&self) -> bool {
        self.saved.side.color() == self.pos.side_to_move()
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mood {
    Waiting,
    Thinking,
    Moving,
    Concerned,
    Focused,
    Excited,
}

struct PiecePress {
    origin: Point,
    was_selected: bool,
    dragging: Option<(Point, Duration)>,
}

struct Motion {
    before: Position,
    start: Duration,
    dragged_from: Option<Point>,
}

#[derive(Default)]
pub struct Module {
    preferences: Preferences,
    game: Game,
    dirty: bool,
    pub save_error: bool,
    slide: Slide,
    zoom: Slide,
    now: Duration,
    selected: Option<Square>,
    selection_at: Duration,
    press: Option<PiecePress>,
    returning: Option<(Point, Duration)>,
    promotion: Option<Square>,
    menu: Slide,
    motion: Option<Motion>,
    reset_at: Option<Duration>,
    thinking_at: Option<Duration>,
    pending: bool,
    reply: Option<(Move, i32)>,
    engine_error: bool,
    score: i32,
}

impl Default for Game {
    fn default() -> Self {
        Self::new(Side::default())
    }
}

impl Module {
    pub fn restore(&mut self, saved: Saved) -> bool {
        if let Some(game) = Game::restore(saved) {
            self.game = game;
            true
        } else {
            false
        }
    }

    pub fn take_save(&mut self) -> Option<&Saved> {
        std::mem::take(&mut self.dirty).then_some(&self.game.saved)
    }

    pub fn configure(&mut self, prefs: Preferences) {
        self.preferences = prefs;
        if self.game.saved.moves.is_empty() && self.game.saved.side != prefs.color {
            self.restart();
        }
    }

    fn restart(&mut self) {
        self.game = Game::new(self.preferences.color);
        self.dirty = true;
        self.motion = None;
        self.score = 0;
        self.select(None);
        self.reset_at = Some(self.now);
        self.thinking_at = None;
        self.reply = None;
        self.pending = false;
        self.engine_error = false;
    }

    pub fn toggle(&mut self) {
        if self.slide.position.is_zero() {
            self.zoom = Slide::default();
        }
        self.slide.opening = !self.slide.opening;
        self.menu.opening = false;
        self.press = None;
        self.returning = None;
    }

    pub fn close_menu(&mut self) {
        self.menu.opening = false;
    }

    pub fn is_open(&self) -> bool {
        self.slide.opening
    }

    pub fn progress(&self) -> f64 {
        self.slide.progress()
    }

    pub fn raised(&self) -> bool {
        self.progress() > 0. && (self.zoom.opening || !self.zoom.position.is_zero())
    }

    pub fn focus(&self) -> f64 {
        self.zoom.progress() * self.progress()
    }

    fn scale(&self) -> f64 {
        (36. + 16. * self.zoom.progress()) / f64::from(CELL)
    }

    fn local(&self, x: i32, y: i32) -> (i32, i32) {
        let unscale = |v: i32| (f64::from(v) / self.scale()).floor() as i32;
        (unscale(x), unscale(y))
    }

    pub fn bounds(&self, anchor: Point) -> Rect {
        let (w, h) = SIZE;
        let (width, height) = (super::WIDTH as i32, super::HEIGHT as i32);
        let home = widgets::clamp(anchor.x, anchor.y, w, h);
        let center = |start: i32, total: i32, size: i32| {
            let p = self.zoom.progress();
            (f64::from(start) * (1. - p) + f64::from(total - size) * 0.5 * p).round() as i32
        };
        let w = (CANVAS.0 as f64 * self.scale()).round() as i32;
        let h = (CANVAS.1 as f64 * self.scale()).round() as i32;
        let x = center(home.x, width, w);
        let y = center(home.y, height, h);
        Rect(
            x,
            y - ((y + h) as f64 * (1. - self.progress())).round() as i32,
            w,
            h,
        )
    }

    pub fn animating(&self) -> bool {
        let active = |s: &Slide| s.position != if s.opening { SLIDE } else { Duration::ZERO };
        active(&self.slide)
            || self.slide.opening
                && (active(&self.zoom)
                    || active(&self.menu)
                    || self.dragging().is_some()
                    || self.returning.is_some()
                    || self.motion.is_some()
                    || self.reset_at.is_some()
                    || self.now - self.selection_at < Duration::from_millis(200))
    }

    pub fn update(&mut self, now: Duration) {
        let delta = now.saturating_sub(self.now);
        self.now = now;
        if self
            .returning
            .is_some_and(|(_, start)| now - start >= Duration::from_millis(180))
        {
            self.returning = None;
        }
        self.slide.advance(delta);
        self.zoom.advance(delta);
        self.menu.advance(delta.saturating_mul(2));
        if self
            .motion
            .as_ref()
            .is_some_and(|m| now - m.start >= MOVE_TIME)
        {
            self.motion = None;
        }
        if self.reset_at.is_some_and(|t| now - t >= SLIDE) {
            self.reset_at = None;
        }
        if !self.slide.opening
            || self.menu.opening
            || self.motion.is_some()
            || self.game.human()
            || self.game.outcome.is_some()
        {
            return;
        }
        let started = *self.thinking_at.get_or_insert(now);
        if now - started >= THINK_TIME && self.slide.position == SLIDE {
            if let Some((mv, score)) = self.reply.take() {
                self.score = score;
                self.play(mv);
            }
        }
    }

    pub fn request(&mut self) -> Option<(Vec<String>, Level)> {
        if self.thinking_at.is_none() || self.pending || self.reply.is_some() || self.engine_error {
            return None;
        }
        self.pending = true;
        Some((self.game.saved.moves.clone(), self.preferences.difficulty))
    }

    pub fn receive(&mut self, answer: Option<(Move, i32)>) {
        if self.pending {
            self.pending = false;
            self.reply = answer.filter(|(mv, _)| self.game.legal.as_slice().contains(mv));
            self.engine_error = self.reply.is_none();
        }
    }

    fn play(&mut self, mv: Move) {
        self.motion = Some(Motion {
            before: self.game.pos.clone(),
            start: self.now,
            dragged_from: self.dragging().map(|(point, _)| point),
        });
        self.thinking_at = None;
        self.game.play(mv);
        self.dirty = true;
        self.select(None);
    }

    fn mood(&self) -> Mood {
        if let Some(m) = &self.motion {
            if m.before.side_to_move() != self.game.saved.side.color() {
                return Mood::Moving;
            }
        }
        if self.game.outcome == Some(Outcome::Mate) {
            return if self.game.human() {
                Mood::Excited
            } else {
                Mood::Concerned
            };
        }
        if self.game.outcome.is_some() {
            return Mood::Waiting;
        }
        if let Some(t) = self.thinking_at {
            if self.now - t < Duration::from_millis(600) {
                return Mood::Thinking;
            }
            return Mood::Focused;
        }
        if self.score < -150 || (!self.game.human() && self.game.pos.in_check()) {
            Mood::Concerned
        } else if self.score > 150 || (self.game.human() && self.game.pos.in_check()) {
            Mood::Excited
        } else if self.selected.is_some() {
            Mood::Focused
        } else {
            Mood::Waiting
        }
    }

    fn square(&self, col: i32, row: i32) -> Square {
        let (file, rank) = if self.game.saved.side == Side::White {
            (col, 7 - row)
        } else {
            (7 - col, row)
        };
        Square::from_file_rank(file as u8, rank as u8)
    }

    fn select(&mut self, square: Option<Square>) {
        self.selection_at = self.now;
        self.selected = square;
        self.promotion = None;
        self.press = None;
        self.returning = None;
    }

    fn try_move(&mut self, target: Square, promotion: Option<Piece>) -> bool {
        let candidate = self.game.legal.iter().find(|m| {
            Some(m.from()) == self.selected
                && m.to() == target
                && (promotion.is_none() || m.promotion() == promotion)
        });
        let Some(mv) = candidate else {
            return false;
        };
        if mv.is_promotion() && promotion.is_none() {
            self.promotion = Some(target);
            self.selection_at = self.now;
        } else {
            self.play(mv);
        }
        true
    }

    fn menu_offset(&self) -> i32 {
        ((self.menu.progress() - 1.) * 24.).round() as i32
    }

    fn promotion_offset(&self) -> i32 {
        let t = ((self.now - self.selection_at).as_secs_f64() / 0.18).min(1.);
        (28. * (1. - t).powi(3)).round() as i32
    }

    pub fn press(&mut self, x: i32, y: i32) -> bool {
        if !self.slide.opening {
            return false;
        }
        let (x, y) = self.local(x, y);
        if self.menu.opening {
            let y = y - self.menu_offset();
            if ZOOM.local(x, y).is_some() {
                self.zoom.opening = !self.zoom.opening;
            } else if RESTART.local(x, y).is_some() {
                self.restart();
            }
            self.menu.opening = false;
            return false;
        }
        if PIP.local(x, y).is_some() {
            self.menu.opening = true;
            return false;
        }
        if let Some(target) = self.promotion {
            for (i, piece) in PROMOTIONS.into_iter().enumerate() {
                if choice(i).local(x, y - self.promotion_offset()).is_some() {
                    self.try_move(target, Some(piece));
                    return false;
                }
            }
            self.select(None);
            return false;
        }
        let Some((x, y)) = BOARD.local(x, y) else {
            if self.engine_error {
                self.engine_error = false;
            }
            return !self.raised(); // Hold the player strip to move the compact widget.
        };
        if !self.game.human() || self.game.outcome.is_some() || self.motion.is_some() {
            return false;
        }
        let sq = self.square(x / CELL, y / CELL);
        if !self.try_move(sq, None) {
            let own = self
                .game
                .pos
                .color_bb(self.game.saved.side.color())
                .contains(sq);
            let was_selected = self.selected == Some(sq);
            if !was_selected {
                self.select(own.then_some(sq));
            }
            if own {
                self.returning = None;
                self.press = Some(PiecePress {
                    origin: Point {
                        x: x + BOARD.0,
                        y: y + BOARD.1,
                    },
                    was_selected,
                    dragging: None,
                });
            }
        }
        false
    }

    fn dragging(&self) -> Option<(Point, Duration)> {
        self.press.as_ref()?.dragging
    }

    pub fn drag(&mut self, x: i32, y: i32) -> bool {
        let (x, y) = self.local(x, y);
        let Some(press) = &mut self.press else {
            return false;
        };
        if let Some((point, _)) = &mut press.dragging {
            *point = Point { x, y };
        } else if press.origin.x.abs_diff(x).max(press.origin.y.abs_diff(y)) >= 4 {
            press.dragging = Some((Point { x, y }, self.now));
        }
        true
    }

    pub fn release(&mut self, x: i32, y: i32) {
        let Some(press) = &self.press else {
            return;
        };
        let was_selected = press.was_selected;
        // A quick flick can arrive without an intermediate motion event.
        if x >= 0 && y >= 0 {
            self.drag(x, y);
        }
        if let Some((point, _)) = self.dragging() {
            let (x, y) = self.local(x, y);
            let moved = BOARD
                .local(x, y)
                .is_some_and(|(x, y)| self.try_move(self.square(x / CELL, y / CELL), None));
            if !moved {
                self.returning = Some((point, self.now));
            }
        } else if was_selected {
            self.select(None);
        }
        self.press = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open() -> Module {
        let mut m = Module::default();
        m.toggle();
        m.update(SLIDE);
        m
    }

    fn saved(moves: &str) -> Saved {
        Saved {
            side: Side::White,
            moves: moves.split_whitespace().map(str::to_owned).collect(),
        }
    }

    fn tap(m: &mut Module, x: i32, y: i32) {
        let x = (f64::from(x) * m.scale()).round() as i32;
        let y = (f64::from(y) * m.scale()).round() as i32;
        m.press(x, y);
        m.release(x, y);
    }

    #[test]
    fn select_move_hide_and_resume_waiting_for_the_computer() {
        let mut m = open();
        assert_eq!(m.mood(), Mood::Waiting);
        tap(&mut m, 236, 320);
        assert_eq!(m.selected, Some(Square::E2));
        assert_eq!(m.mood(), Mood::Focused);
        tap(&mut m, 236, 224);
        assert_eq!(m.take_save().unwrap().moves, ["e2e4"]);
        assert!(m.request().is_none());
        m.update(SLIDE + MOVE_TIME);
        assert_eq!(m.mood(), Mood::Thinking);
        assert_eq!(m.request().unwrap().1, Level::Medium);
        assert!(m.request().is_none());
        m.toggle();
        m.receive(Some((m.game.pos.parse_uci_move("e7e5").unwrap(), 200)));
        m.update(Duration::from_secs(3));
        assert_eq!(m.game.saved.moves.len(), 1);
        m.toggle();
        m.update(Duration::from_secs(4));
        assert_eq!(m.mood(), Mood::Moving);
        m.update(Duration::from_secs(5));
        assert_eq!(m.mood(), Mood::Excited);
        assert_eq!(m.take_save().unwrap().moves, ["e2e4", "e7e5"]);
        assert!(m.take_save().is_none());
    }

    #[test]
    fn maximize_preserves_selection_and_restores_the_compact_anchor() {
        let mut m = open();
        let home = Point { x: 112, y: 112 };
        let (w, h) = SIZE;
        tap(&mut m, 236, 320);
        tap(&mut m, 466, 80);
        m.update(SLIDE * 2);
        tap(&mut m, 412, 180);
        assert!(m.raised() && m.animating());
        m.update(SLIDE * 3);
        let Rect(x, y, big_w, big_h) = m.bounds(home);
        assert_eq!(x * 2 + big_w, 800);
        assert!((y * 2 + big_h - 480).abs() <= 1 && big_h > h && big_w > w);
        tap(&mut m, 236, 224);
        assert_eq!(m.game.saved.moves, ["e2e4"]);
        tap(&mut m, 466, 80);
        m.update(SLIDE * 4);
        tap(&mut m, 412, 180);
        m.update(SLIDE * 5);
        let Rect(x, y, rw, rh) = m.bounds(home);
        assert_eq!((x, y, rw, rh), (112, 112, w, h));
        assert!(!m.raised());
    }

    #[test]
    fn selected_piece_can_drag_again_after_an_illegal_drop() {
        let mut m = open();
        tap(&mut m, 236, 320);
        m.press(177, 240);
        m.drag(178, 241);
        assert!(m.dragging().is_none());
        m.drag(141, 168);
        m.update(SLIDE * 2);
        assert!(m.animating());
        m.release(141, 168);
        assert!(m.returning.is_some() && m.take_save().is_none());
        m.update(SLIDE * 3);
        assert!(m.returning.is_none() && !m.animating());
        m.press(177, 240);
        m.drag(177, 168);
        m.release(177, 168);
        assert_eq!(m.take_save().unwrap().moves, ["e2e4"]);
        assert!(m.dragging().is_none());
    }

    #[test]
    fn changing_color_does_not_discard_game_and_restart_rejects_old_reply() {
        let mut m = open();
        m.press(177, 240);
        m.drag(177, 168);
        m.release(177, 168);
        m.update(SLIDE * 2);
        let reply = m.game.pos.parse_uci_move("e7e5").unwrap();
        assert!(m.request().is_some());
        m.configure(Preferences {
            color: Side::Black,
            difficulty: Level::Hard,
        });
        assert_eq!(m.game.saved.side, Side::White);
        tap(&mut m, 466, 80);
        m.update(SLIDE * 3);
        tap(&mut m, 412, 256);
        m.receive(Some((reply, 0)));
        m.update(SLIDE * 4);
        assert_eq!(m.game.saved.side, Side::Black);
        assert_eq!(m.square(0, 0), Square::H1);
        assert_eq!(m.request(), Some((vec![], Level::Hard)));
        let first = m.game.pos.parse_uci_move("e2e4").unwrap();
        m.receive(Some((first, -200)));
        m.update(SLIDE * 7);
        m.update(SLIDE * 8);
        assert_eq!(m.mood(), Mood::Concerned);
        assert_eq!(m.game.saved.moves, ["e2e4"]);
    }

    #[test]
    fn reload_validates_history_and_preserves_special_moves_and_draws() {
        assert!(Game::restore(saved("e2e5")).is_none());
        for moves in [
            "e2e4 a7a6 e4e5 d7d5 e5d6",
            "e2e4 e7e5 g1f3 b8c6 f1b5 a7a6 b5a4 g8f6 e1g1",
        ] {
            let game = Game::restore(saved(moves)).unwrap();
            let data = serde_json::to_vec(&game.saved).unwrap();
            let restored = Game::restore(serde_json::from_slice(&data).unwrap()).unwrap();
            assert_eq!(restored.pos, game.pos);
            assert_eq!(restored.history, game.history);
        }
        let draw = Game::restore(saved("g1f3 g8f6 f3g1 f6g8 g1f3 g8f6 f3g1 f6g8")).unwrap();
        assert_eq!(draw.outcome, Some(Outcome::Draw("Repetition")));
        let mate = Game::restore(saved("f2f3 e7e5 g2g4 d8h4")).unwrap();
        assert_eq!(mate.outcome, Some(Outcome::Mate));
        assert!(mate.human());
    }

    #[test]
    fn promotion_waits_for_a_choice_and_supports_underpromotion() {
        let mut m = open();
        assert!(m.restore(saved("a2a4 h7h5 a4a5 h5h4 a5a6 h4h3 a6b7 h3g2")));
        tap(&mut m, 92, 80);
        tap(&mut m, 44, 32);
        assert_eq!(m.promotion, Some(Square::A8));
        assert!(m.take_save().is_none());
        m.update(SLIDE * 2);
        let r = choice(3);
        tap(&mut m, r.0 + 32, r.1 + 32);
        assert_eq!(
            m.game.pos.piece_on(Square::A8),
            Some((Color::White, Piece::Knight))
        );
        assert_eq!(m.take_save().unwrap().moves.last().unwrap(), "b7a8n");
    }
}
