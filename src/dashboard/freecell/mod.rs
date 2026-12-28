mod art;
mod draw;
mod game;
use super::{
    ui::Rect,
    widgets::{self, Point},
    Slide, SLIDE,
};
pub use art::icon;
use game::*;
use serde::{Deserialize, Serialize};
use std::time::Duration;

pub const SIZE: (i32, i32) = (440, 312);
const CLOVER: Rect = Rect(184, 0, 72, 72);
const UNDO: Rect = Rect(344, 264, 96, 48);
const TABLE: i32 = 76;
const BOTTOM: i32 = 260;
const HEIGHT: i32 = 64;
const WIDTH: i32 = 46;
const FLY: Duration = Duration::from_millis(210);

#[derive(Clone, Copy, Default, Serialize, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Single,
    #[default]
    Double,
    Drag,
}

#[derive(Clone, Copy, Serialize, Deserialize, Eq, PartialEq)]
#[serde(default)]
pub struct Preferences {
    mode: Mode,
    auto: bool,
    shade: bool,
    blend: bool,
    sequential: bool,
    confirm: bool,
    warnings: bool,
    left: bool,
    undo: Option<usize>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            mode: Mode::Double,
            auto: true,
            shade: true,
            blend: false,
            sequential: false,
            confirm: true,
            warnings: true,
            left: false,
            undo: None,
        }
    }
}

fn step(len: usize) -> i32 {
    ((BOTTOM - TABLE - HEIGHT) / len.saturating_sub(1).max(1) as i32).min(20)
}

fn slot(pile: usize) -> Rect {
    if pile < CELLS {
        Rect(15 + 52 * pile as i32, TABLE, WIDTH, HEIGHT)
    } else {
        let x = if pile < HOMES { 10 } else { 258 };
        Rect(x + 44 * (pile % 4) as i32, 10, 40, 56)
    }
}

fn card_rect(board: &Board, pile: usize, row: usize) -> Rect {
    let mut r = slot(pile);
    if pile < CELLS {
        r.1 += step(board.0[pile].len()) * row as i32;
    }
    r
}

#[derive(Default, Clone, Copy)]
enum Menu {
    #[default]
    Actions,
    Confirm(u32),
    Number(u32),
}

const ACTIONS: [Rect; 4] = [
    Rect(72, 92, 144, 48),
    Rect(224, 92, 144, 48),
    Rect(72, 148, 144, 48),
    Rect(224, 148, 144, 48),
];
fn digit(i: i32) -> Rect {
    Rect(84 + (i % 5) * 56, 108 + (i / 5) * 56, 48, 48)
}
const BACK: Rect = Rect(84, 220, 104, 48);
const DEAL: Rect = Rect(196, 220, 160, 48);

#[derive(Clone, Copy)]
struct Drag {
    origin: Point,
    pointer: Point,
    started: Duration,
}

struct Press {
    origin: Point,
    drag: Option<Drag>,
    was_selected: bool,
    quick: bool,
}

struct Motion {
    before: Board,
    start: Duration,
    dragged: Option<(Pick, Drag)>,
}

#[derive(Default)]
pub struct Module {
    prefs: Preferences,
    game: Game,
    dirty: bool,
    pub save_error: bool,
    slide: Slide,
    zoom: Slide,
    menu: Slide,
    page: Menu,
    now: Duration,
    selected: Option<Pick>,
    pressed: Option<Press>,
    selected_at: Duration,
    motion: Option<Motion>,
    reset: Option<Duration>,
    miss: Option<Duration>,
    undo_at: Option<Duration>,
    find_rank: Option<u8>,
}

impl Module {
    pub fn configure(&mut self, prefs: Preferences) {
        self.prefs = prefs;
    }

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

    pub fn toggle(&mut self) {
        if self.slide.position.is_zero() {
            self.zoom = Slide::default();
        }
        self.slide.opening = !self.slide.opening;
        self.close_menu();
        self.clear();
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
        1. + self.zoom.progress() * 0.5
    }

    pub fn bounds(&self, anchor: Point) -> Rect {
        let home = widgets::clamp(anchor.x, anchor.y, SIZE.0, SIZE.1);
        let center = |start: i32, total: u32, size: i32| {
            (start as f64
                + ((total as i32 - size) as f64 / 2. - start as f64) * self.zoom.progress())
            .round() as i32
        };
        let w = (SIZE.0 as f64 * self.scale()).round() as i32;
        let h = (SIZE.1 as f64 * self.scale()).round() as i32;
        let x = center(home.x, super::WIDTH, w);
        let y = center(home.y, super::HEIGHT, h);
        Rect(
            x,
            y - ((y + h) as f64 * (1. - self.progress())).round() as i32,
            w,
            h,
        )
    }

    pub fn animating(&self) -> bool {
        self.slide.animating()
            || self.is_open()
                && (self.zoom.animating()
                    || self.menu.animating()
                    || self.motion.is_some()
                    || self.reset.is_some()
                    || self.miss.is_some()
                    || self.undo_at.is_some()
                    || self.pressed.is_some()
                    || self.now - self.selected_at < FLY)
    }

    pub fn update(&mut self, now: Duration) {
        let dt = now.saturating_sub(self.now);
        self.now = now;
        self.slide.advance(dt);
        self.zoom.advance(dt);
        self.menu.advance(dt * 2);
        if self.motion.as_ref().is_some_and(|m| now - m.start >= FLY) {
            self.motion = None;
        }
        for at in [&mut self.miss, &mut self.reset, &mut self.undo_at] {
            if at.is_some_and(|t| now - t >= SLIDE) {
                *at = None;
            }
        }
    }

    fn undo_rect(&self) -> Rect {
        if self.prefs.left {
            Rect(0, UNDO.1, UNDO.2, UNDO.3)
        } else {
            UNDO
        }
    }

    fn can_undo(&self) -> bool {
        self.game.moves() > 0 && self.prefs.undo.is_none_or(|n| self.game.saved.undos < n)
    }

    fn clear(&mut self) {
        self.find_rank = None;
        self.selected = None;
        self.pressed = None;
    }

    fn start_deal(&mut self, number: u32) {
        self.clear();
        self.game.deal(number);
        self.dirty = true;
        self.motion = None;
        self.reset = Some(self.now);
        self.close_menu();
    }

    fn request_deal(&mut self, number: u32) {
        if self.prefs.confirm && self.game.moves() > 0 && !self.game.board.won() {
            self.page = Menu::Confirm(number);
        } else {
            self.start_deal(number);
        }
    }

    fn menu_offset(&self) -> i32 {
        ((self.menu.progress() - 1.) * 16.).round() as i32
    }

    fn menu_tap(&mut self, x: i32, y: i32) {
        let y = y - self.menu_offset();
        let hit = |r: Rect| r.local(x, y).is_some();
        let current = self.game.saved.number;
        match self.page {
            Menu::Actions if hit(ACTIONS[0]) => {
                self.zoom.opening = !self.zoom.opening;
                self.close_menu();
            }
            Menu::Actions if hit(ACTIONS[1]) => self.request_deal(current),
            Menu::Actions if hit(ACTIONS[2]) => {
                let advance = if self.prefs.sequential {
                    1
                } else {
                    1 + getrandom::u32().unwrap_or(0) % (MAX_DEAL - 1)
                };
                self.request_deal((current - 1 + advance) % MAX_DEAL + 1);
            }
            Menu::Actions if hit(ACTIONS[3]) => self.page = Menu::Number(0),
            Menu::Confirm(n) if hit(ACTIONS[3]) => self.start_deal(n),
            Menu::Number(n) if hit(BACK) => self.page = Menu::Number(n / 10),
            Menu::Number(n) if hit(DEAL) => {
                if n > 0 {
                    self.request_deal(n);
                }
            }
            Menu::Number(n) => {
                if let Some(i) = (0..10).find(|&i| hit(digit(i))) {
                    let next = n * 10 + (i as u32 + 1) % 10;
                    if next <= MAX_DEAL {
                        self.page = Menu::Number(next);
                    }
                } else {
                    self.close_menu();
                }
            }
            _ => self.close_menu(),
        }
    }

    fn local(&self, x: i32, y: i32) -> Point {
        let unscale = |v| (f64::from(v) / self.scale()).floor() as i32;
        Point {
            x: unscale(x),
            y: unscale(y),
        }
    }

    fn target(Point { x, y }: Point) -> Option<usize> {
        if !(0..264).contains(&y) || !(0..SIZE.0).contains(&x) {
            return None;
        }
        if y >= 71 {
            return Some(((x - 12) / 52).clamp(0, 7) as usize);
        }
        (CELLS..PILES).find(|&i| {
            let Rect(left, _, w, _) = slot(i);
            (left - 2..left + w + 2).contains(&x)
        })
    }

    fn hit_card(&self, pile: usize, y: i32) -> Option<Pick> {
        let len = self.game.board.0[pile].len();
        if pile >= HOMES || len == 0 {
            return None;
        }
        let last = card_rect(&self.game.board, pile, len - 1);
        if y >= last.1 + last.3 + 4 {
            return None;
        }
        let count = if y >= last.1 || pile >= CELLS {
            1
        } else {
            len - ((y - TABLE).max(0) / step(len)) as usize
        };
        Some(Pick { pile, count })
    }

    fn animate(&mut self, before: Board) {
        let dragged = self
            .selected
            .zip(self.pressed.as_ref().and_then(|p| p.drag));
        self.motion = Some(Motion {
            before,
            start: self.now,
            dragged,
        });
        self.clear();
    }

    fn play(&mut self, pick: Pick, to: usize) {
        let before = self.game.board.clone();
        if self.game.play(pick, to, self.prefs.auto) {
            self.dirty = true;
        } else {
            self.miss = Some(self.now);
        }
        self.animate(before);
    }

    pub fn press(&mut self, x: i32, y: i32) -> bool {
        if !self.is_open() {
            return false;
        }
        let origin @ Point { x, y } = self.local(x, y);
        if self.menu.opening {
            self.menu_tap(x, y);
            return false;
        }
        if CLOVER.local(x, y).is_some() {
            self.menu.opening = true;
            self.page = Menu::Actions;
            return false;
        }
        if self.undo_rect().local(x, y).is_some() {
            self.undo_at = Some(self.now);
            if self.can_undo() {
                let before = self.game.board.clone();
                self.game.undo();
                self.animate(before);
                self.dirty = true;
            }
            return false;
        }
        let Some(pile) = Self::target(origin) else {
            self.clear();
            return !self.raised();
        };
        self.motion = None;
        self.miss = None;
        if let Some(pick) = self.selected {
            if self.game.board.legal(pick, pile) {
                self.play(pick, pile);
                return false;
            }
        }
        let Some(pick) = self.hit_card(pile, y) else {
            self.clear();
            self.miss = Some(self.now);
            return false;
        };
        if self.game.board.run(pick).is_none() {
            self.clear();
            let cards = &self.game.board.0[pile];
            self.find_rank = Some(cards[cards.len() - pick.count].rank());
            self.selected_at = self.now;
            return false;
        }
        let was_selected = self.selected == Some(pick);
        let quick = was_selected && self.now - self.selected_at < Duration::from_millis(420);
        self.selected = Some(pick);
        self.selected_at = self.now;
        self.pressed = Some(Press {
            origin,
            drag: None,
            was_selected,
            quick,
        });
        false
    }

    pub fn drag(&mut self, x: i32, y: i32) -> bool {
        let Point { x, y } = self.local(x, y);
        let Some(p) = &mut self.pressed else {
            return false;
        };
        let pointer = Point { x, y };
        if let Some(drag) = &mut p.drag {
            drag.pointer = pointer;
        } else if p.origin.x.abs_diff(x).max(p.origin.y.abs_diff(y)) >= 4 {
            p.drag = Some(Drag {
                origin: p.origin,
                pointer,
                started: self.now,
            });
        }
        true
    }

    pub fn release(&mut self, x: i32, y: i32) {
        self.find_rank = None;
        let Some(pick) = self.selected else { return };
        // A release may be the only motion event on a quick flick. For a
        // cancelled gesture, return from the last real pointer position.
        let target = Self::target(self.local(x, y));
        if target.is_some() {
            self.drag(x, y);
        }
        let Some(press) = &self.pressed else { return };
        if press.drag.is_some() {
            let to = target.unwrap_or(pick.pile);
            self.play(pick, to);
        } else if target.is_none() {
            self.clear();
        } else if self.prefs.mode == Mode::Single || press.quick && self.prefs.mode == Mode::Double
        {
            if let Some(to) = self.game.board.shortcut(pick) {
                self.play(pick, to);
            } else {
                self.miss = Some(self.now);
                self.clear();
            }
        } else if self.prefs.mode == Mode::Drag || press.was_selected {
            self.clear();
        }
        self.pressed = None;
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

    fn tap(m: &mut Module, x: i32, y: i32) {
        let x = (x as f64 * m.scale()).round() as i32;
        let y = (y as f64 * m.scale()).round() as i32;
        m.press(x, y);
        m.release(x, y);
    }

    #[test]
    fn drag_selected_card_after_pause_then_hide_restore_and_undo() {
        let mut m = open();
        tap(&mut m, 38, 223);
        m.update(SLIDE * 3);
        m.press(38, 223);
        assert!(m.drag(30, 36));
        m.release(30, 36);
        assert_eq!(m.game.board.0[CELLS], [Card(23)]);
        let saved = serde_json::to_vec(m.take_save().unwrap()).unwrap();
        assert!(m.take_save().is_none());
        m.toggle();
        m.update(SLIDE * 4);
        m.toggle();
        assert_eq!(m.game.moves(), 1);
        let mut restored = open();
        assert!(restored.restore(serde_json::from_slice(&saved).unwrap()));
        assert_eq!(m.game.board, restored.game.board);
        tap(&mut restored, 390, 284);
        assert_eq!(restored.game.board, Board::deal(1));
        assert!(restored.take_save().is_some());
    }

    #[test]
    fn wiggle_starts_after_slop_and_cancel_returns_from_last_position() {
        let mut m = open();
        m.press(38, 223);
        m.drag(41, 225);
        assert!(m.pressed.as_ref().unwrap().drag.is_none());
        m.update(SLIDE * 2);
        m.drag(62, 184);
        m.update(SLIDE * 3);
        m.drag(97, 121);
        assert!(m.animating());
        m.release(-1, -1);
        let (_, drag) = m.motion.as_ref().unwrap().dragged.unwrap();
        assert_eq!(drag.started, SLIDE * 2);
        assert_eq!(drag.pointer, Point { x: 97, y: 121 });
        assert!(m.take_save().is_none());
        m.update(SLIDE * 4);
        assert!(!m.animating());
    }

    #[test]
    fn enlarged_board_drags_a_run_as_one_move() {
        let mut m = open();
        m.game.deal(44);
        m.zoom.opening = true;
        m.update(SLIDE * 2);
        // Three of diamonds onto four of clubs, then both onto five of diamonds.
        m.press(213, 330);
        m.release(369, 300);
        m.update(SLIDE * 3);
        m.press(369, 279);
        m.drag(438, 275);
        m.update(SLIDE * 4);
        m.release(525, 300);
        assert_eq!(m.motion.as_ref().unwrap().dragged.unwrap().0.count, 2);
        assert!(m.game.board.0[6].ends_with(&[Card(17), Card(12), Card(9)]));
        assert_eq!(m.game.moves(), 2);
    }

    #[test]
    fn modes_support_shortcuts_target_selection_and_invalid_drops() {
        let mut m = open();
        tap(&mut m, 38, 223);
        tap(&mut m, 30, 36);
        assert_eq!(m.game.moves(), 1);
        tap(&mut m, 90, 223);
        tap(&mut m, 90, 223);
        assert_eq!(m.game.moves(), 2);
        m.prefs.mode = Mode::Single;
        tap(&mut m, 142, 223);
        assert_eq!(m.game.moves(), 3);
        m.prefs.mode = Mode::Drag;
        tap(&mut m, 195, 223);
        assert!(m.selected.is_none());
        m.press(195, 223);
        m.release(30, 36);
        assert_eq!(m.game.moves(), 3);
        assert!(m.miss.is_some());
        m.prefs.undo = Some(1);
        tap(&mut m, 390, 284);
        tap(&mut m, 390, 284);
        assert_eq!(m.game.moves(), 2);
    }

    #[test]
    fn clover_zooms_confirms_and_selects_numbered_deals() {
        let mut m = open();
        tap(&mut m, 220, 40);
        m.update(SLIDE * 2);
        tap(&mut m, 144, 116);
        m.update(SLIDE * 3);
        let Rect(x, y, w, h) = m.bounds(Point { x: 16, y: 100 });
        assert_eq!((x * 2 + w, y * 2 + h), (800, 480));
        assert!(m.raised());
        tap(&mut m, 38, 223);
        tap(&mut m, 30, 36);
        tap(&mut m, 220, 40);
        m.update(SLIDE * 4);
        tap(&mut m, 296, 116);
        assert!(matches!(m.page, Menu::Confirm(1)));
        tap(&mut m, 296, 172);
        assert_eq!(m.game.moves(), 0);
        m.update(SLIDE * 5);
        tap(&mut m, 220, 40);
        m.update(SLIDE * 6);
        tap(&mut m, 296, 172);
        tap(&mut m, 164, 132);
        tap(&mut m, 276, 244);
        assert_eq!(m.game.board, Board::deal(2));
        assert_eq!(m.take_save().unwrap().number, 2);
    }
}
