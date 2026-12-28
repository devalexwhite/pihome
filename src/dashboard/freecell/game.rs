use serde::{Deserialize, Serialize};

pub const CELLS: usize = 8;
pub const HOMES: usize = 12;
pub const PILES: usize = 16;
pub const MAX_DEAL: u32 = 2_097_151;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Card(pub u8);

impl Card {
    pub fn rank(self) -> u8 {
        self.0 / 4 + 1
    }

    // Clubs, diamonds, hearts, spades.
    pub fn suit(self) -> usize {
        (self.0 % 4).into()
    }

    pub fn red(self) -> bool {
        matches!(self.suit(), 1 | 2)
    }

    fn fits(self, below: Self) -> bool {
        self.red() != below.red() && self.rank() + 1 == below.rank()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Pick {
    pub pile: usize,
    pub count: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Board(pub [Vec<Card>; PILES]);

impl Board {
    pub fn deal(number: u32) -> Self {
        // The classic numbered FreeCell shuffle. Draw row-wise, replacing
        // each drawn card with the last card remaining in the deck.
        let mut seed = number;
        let mut deck: Vec<_> = (0..52).map(Card).collect();
        let mut board = Self::default();
        for i in 0..52 {
            seed = seed.wrapping_mul(214013).wrapping_add(2531011);
            let index = ((seed >> 16) & 0x7fff) as usize % deck.len();
            board.0[i % CELLS].push(deck.swap_remove(index));
        }
        board
    }

    pub fn won(&self) -> bool {
        self.0[HOMES..].iter().all(|p| p.len() == 13)
    }

    fn capacity(&self, to: usize) -> usize {
        let empty = |i: &usize| *i != to && self.0[*i].is_empty();
        (1 + (CELLS..HOMES).filter(empty).count()) << (0..CELLS).filter(empty).count()
    }

    pub fn run(&self, pick: Pick) -> Option<&[Card]> {
        if pick.pile >= HOMES || pick.count == 0 {
            return None;
        }
        let pile = &self.0[pick.pile];
        let cards = &pile[pile.len().checked_sub(pick.count)?..];
        cards
            .windows(2)
            .all(|pair| pair[1].fits(pair[0]))
            .then_some(cards)
    }

    pub fn legal(&self, pick: Pick, to: usize) -> bool {
        if pick.pile == to || to >= PILES {
            return false;
        }
        let Some(cards) = self.run(pick) else {
            return false;
        };
        let dest = &self.0[to];
        let card = cards[0];
        if to < CELLS {
            (pick.count == 1 || pick.count <= self.capacity(to))
                && dest.last().is_none_or(|&other| card.fits(other))
        } else if to < HOMES {
            pick.count == 1 && dest.is_empty()
        } else {
            pick.count == 1 && card.suit() == to - HOMES && card.rank() as usize == dest.len() + 1
        }
    }

    pub fn shortcut(&self, pick: Pick) -> Option<usize> {
        (0..CELLS)
            .filter(|&i| !self.0[i].is_empty())
            .chain(HOMES..PILES)
            .chain(0..CELLS)
            .chain(CELLS..if pick.pile < CELLS { HOMES } else { CELLS })
            .find(|&i| self.legal(pick, i))
    }

    // Count distinct movable runs, ignoring interchangeable empty slots,
    // transfers between free cells, and sliding an entire pile to a blank.
    pub fn choices(&self) -> usize {
        let mut choices = 0;
        for pile in 0..HOMES {
            for count in 1..=self.0[pile].len() {
                let pick = Pick { pile, count };
                if self.run(pick).is_none() {
                    break;
                }
                if (0..PILES).any(|to| {
                    if to < CELLS
                        && self.0[to].is_empty()
                        && pile < CELLS
                        && count == self.0[pile].len()
                    {
                        return false;
                    }
                    !(pile >= CELLS && (CELLS..HOMES).contains(&to)) && self.legal(pick, to)
                }) {
                    choices += 1;
                    if choices == 2 {
                        return choices;
                    }
                }
            }
        }
        choices
    }

    fn transfer(&mut self, pick: Pick, to: usize) {
        let src = &mut self.0[pick.pile];
        let cards = src.split_off(src.len() - pick.count);
        self.0[to].extend(cards);
    }

    fn auto_home(&mut self) {
        // Never take away a card that could still support a lower rank.
        loop {
            let next = self.0[HOMES..].iter().map(Vec::len).min().unwrap() + 1;
            let Some(pile) = (0..HOMES).find(|&i| {
                self.0[i]
                    .last()
                    .is_some_and(|card| card.rank() as usize == next)
            }) else {
                break;
            };
            let to = HOMES + self.0[pile].last().unwrap().suit();
            self.transfer(Pick { pile, count: 1 }, to);
        }
    }
}

#[derive(Clone, Copy, Serialize, Deserialize)]
struct Turn {
    from: usize,
    count: usize,
    to: usize,
    auto: bool,
}

#[derive(Serialize, Deserialize)]
pub struct Saved {
    pub number: u32,
    turns: Vec<Turn>,
    pub undos: usize,
    pub wins: u32,
    pub losses: u32,
}

pub struct Game {
    pub saved: Saved,
    pub board: Board,
    history: Vec<Board>,
}

impl Default for Game {
    fn default() -> Self {
        Self {
            saved: Saved {
                number: 1,
                turns: vec![],
                undos: 0,
                wins: 0,
                losses: 0,
            },
            board: Board::deal(1),
            history: vec![],
        }
    }
}

impl Game {
    pub fn restore(saved: Saved) -> Option<Self> {
        if !(1..=MAX_DEAL).contains(&saved.number) {
            return None;
        }
        let mut game = Self {
            board: Board::deal(saved.number),
            saved,
            history: vec![],
        };
        // Replay only verified moves. Remember the setting at each turn so
        // changing auto-home never alters saved boards or their undo history.
        let undos = game.saved.undos;
        for t in std::mem::take(&mut game.saved.turns) {
            if !game.play(
                Pick {
                    pile: t.from,
                    count: t.count,
                },
                t.to,
                t.auto,
            ) {
                return None;
            }
        }
        game.saved.undos = undos;
        Some(game)
    }

    pub fn moves(&self) -> usize {
        self.saved.turns.len()
    }

    pub fn play(&mut self, pick: Pick, to: usize, auto: bool) -> bool {
        if !self.board.legal(pick, to) {
            return false;
        }
        self.saved.undos = 0;
        self.history.push(self.board.clone());
        self.board.transfer(pick, to);
        if auto {
            self.board.auto_home();
        }
        self.saved.turns.push(Turn {
            from: pick.pile,
            count: pick.count,
            to,
            auto,
        });
        true
    }

    pub fn undo(&mut self) {
        if let Some(before) = self.history.pop() {
            self.saved.undos = self.saved.undos.saturating_add(1);
            self.board = before;
            self.saved.turns.pop();
        }
    }

    pub fn deal(&mut self, number: u32) {
        if self.board.won() {
            self.saved.wins = self.saved.wins.saturating_add(1);
        } else if self.moves() > 0 && self.saved.number != number {
            self.saved.losses = self.saved.losses.saturating_add(1);
        }
        self.saved.number = number;
        self.saved.undos = 0;
        self.saved.turns.clear();
        self.history.clear();
        self.board = Board::deal(number);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn single(pile: usize) -> Pick {
        Pick { pile, count: 1 }
    }

    #[test]
    fn numbered_deals_use_all_cards_once_and_deal_across() {
        for number in [1, 12345, MAX_DEAL] {
            let board = Board::deal(number);
            let mut cards: Vec<_> = board.0.iter().flatten().map(|c| c.0).collect();
            cards.sort();
            assert_eq!(cards, (0..52).collect::<Vec<_>>());
            for (i, pile) in board.0.iter().enumerate() {
                assert_eq!(
                    pile.len(),
                    if i < 4 {
                        7
                    } else if i < CELLS {
                        6
                    } else {
                        0
                    }
                );
            }
        }
        let b = Board::deal(1);
        assert_eq!(
            b.0[0],
            [
                Card(41),
                Card(49),
                Card(7),
                Card(12),
                Card(11),
                Card(21),
                Card(23)
            ]
        );
        assert_ne!(b, Board::deal(2));
    }

    #[test]
    fn movable_runs_depend_on_both_cells_and_spare_columns() {
        let mut b = Board::default();
        for pile in &mut b.0[..HOMES] {
            pile.push(Card(48));
        }
        b.0[0] = vec![Card(29), Card(24), Card(21), Card(16)]; // 8D 7C 6D 5C
        b.0[1] = vec![Card(35)]; // 9S
        let run = Pick { pile: 0, count: 4 };
        assert!(!b.legal(run, 1));
        b.0[8].clear();
        assert!(!b.legal(run, 1));
        b.0[7].clear();
        assert!(b.legal(run, 1));
        assert!(!b.legal(run, 7)); // the destination is not a spare column
        assert!(!b.legal(run, 8));
        b.0[6].clear();
        assert!(b.legal(run, 7));
        b.0[0][2] = Card(20);
        assert!(!b.legal(run, 7));
    }

    #[test]
    fn foundations_are_suited_and_safe_auto_moves_are_one_turn() {
        let mut g = Game::default();
        let mut b = Board::default();
        for (i, pile) in b.0.iter_mut().take(4).enumerate() {
            *pile = vec![Card(4 + i as u8), Card(i as u8)];
        }
        assert!(!b.legal(single(0), HOMES + 1));
        assert!(b.legal(single(0), HOMES));
        b.transfer(single(0), HOMES);
        assert!(!b.legal(single(HOMES), 0));
        assert!(b.legal(single(0), HOMES));
        b.0[3].pop();
        b.auto_home();
        assert_eq!(b.0[0], [Card(4)]); // keep twos until the last ace arrives
        b.0[3].push(Card(3));
        g.board = b.clone();
        assert!(g.play(single(3), CELLS, true));
        assert!(g.board.0[HOMES..].iter().all(|p| p.len() == 2));
        assert_eq!(g.moves(), 1);
        g.undo();
        assert_eq!(g.board, b);
    }

    #[test]
    fn a_completed_board_can_be_undone_and_counts_once() {
        let mut g = Game {
            board: Board::default(),
            ..Game::default()
        };
        for card in 0..52 {
            g.board.0[HOMES + Card(card).suit()].push(Card(card));
        }
        let king = g.board.0[HOMES].pop().unwrap();
        g.board.0[CELLS].push(king);
        assert_eq!(g.board.choices(), 1);
        assert!(g.play(single(CELLS), HOMES, true));
        assert!(g.board.won());
        g.undo();
        assert!(!g.board.won());
        assert!(g.play(single(CELLS), HOMES, true));
        g.deal(2);
        assert_eq!((g.saved.wins, g.saved.losses), (1, 0));
        assert!(g.play(single(1), CELLS, false));
        g.deal(3);
        assert_eq!((g.saved.wins, g.saved.losses), (1, 1));
    }

    #[test]
    fn restored_turns_validate_indices_and_remember_automatic_moves() {
        let mut g = Game::default();
        assert!(g.play(single(1), CELLS, false));
        let first = g.board.clone();
        assert!(g.play(single(0), CELLS + 1, true));
        let raw = serde_json::to_string(&g.saved).unwrap();
        let mut copy = Game::restore(serde_json::from_str(&raw).unwrap()).unwrap();
        assert_eq!(copy.board, g.board);
        copy.undo();
        assert_eq!(copy.board, first);
        g.saved.turns[0].from = usize::MAX;
        assert!(Game::restore(g.saved).is_none());
    }
}
