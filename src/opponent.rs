//! One lazy engine worker. Each search gets its own reply channel so a restart
//! can discard an outstanding answer, even when the new position is identical.
use crate::dashboard::chess::{Level, Module};
use chess_rs::{
    board::{
        moves::{Move, MoveList},
        Position,
    },
    engine::Engine,
    search::SearchLimits,
};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};

type Answer = (Move, i32);
struct Search {
    moves: Vec<String>,
    level: Level,
    reply: Sender<Answer>,
}

#[derive(Default)]
pub struct Opponent {
    worker: Option<Sender<Search>>,
    response: Option<Receiver<Answer>>,
}

impl Opponent {
    pub fn sync(&mut self, chess: &mut Module) {
        if let Some((moves, level)) = chess.request() {
            let worker = self.worker.get_or_insert_with(|| {
                let (tx, rx) = mpsc::channel::<Search>();
                if let Err(e) = std::thread::Builder::new()
                    .name("chess".into())
                    .stack_size(8 * 1024 * 1024)
                    .spawn(move || {
                        let mut engine = Engine::new();
                        while let Ok(job) = rx.recv() {
                            if let Some(answer) = search(&mut engine, &job.moves, job.level) {
                                let _ = job.reply.send(answer);
                            }
                        }
                    })
                {
                    eprintln!("Cannot start chess worker: {e}");
                }
                tx
            });
            let (reply, result) = mpsc::channel();
            let _ = worker.send(Search {
                moves,
                level,
                reply,
            });
            self.response = Some(result);
        }
        if let Some(rx) = &self.response {
            let answer = match rx.try_recv() {
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    self.worker = None;
                    None
                }
                Ok(reply) => Some(reply),
            };
            self.response = None;
            chess.receive(answer);
        }
    }
}

fn search(engine: &mut Engine, moves: &[String], level: Level) -> Option<Answer> {
    engine.set_position(Position::startpos(), moves).ok()?;
    // Avoid using deep evaluations from a previous game or a stronger setting.
    if moves.len() <= 1 || level != Level::Hard {
        engine.clear_hash();
    }
    let (max_depth, budget) = match level {
        Level::Easy => (Some(1), 150),
        Level::Medium => (Some(5), 500),
        Level::Hard => (None, 1800),
    };
    let result = engine.search(
        SearchLimits {
            max_depth,
            soft_time_ms: Some(budget * 3 / 4),
            hard_time_ms: Some(budget),
            ..Default::default()
        },
        |_| {},
    );
    // A one-ply NNUE search still spots most tactics. Occasionally overlook
    // one on Easy so first-time players get chances to take material.
    if level == Level::Easy && getrandom::u32().unwrap_or(0) % 3 == 1 {
        let mut legal = MoveList::new();
        engine.position().generate_legal(&mut legal);
        if !legal.is_empty() {
            let index = getrandom::u32().unwrap_or(0) as usize % legal.len();
            return Some((legal.as_slice()[index], 0));
        }
    }
    Some((result.best_move, result.score))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_finds_mate_with_the_position_history() {
        let moves = ["f2f3", "e7e5", "g2g4"].map(str::to_owned);
        let mut engine = Engine::new();
        let (mv, score) = search(&mut engine, &moves, Level::Medium).unwrap();
        assert_eq!(mv.to_uci(), "d8h4");
        assert!(score > 150);
    }
}
