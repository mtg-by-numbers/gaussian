//! `gx-core::payment::search::deep`: the steps that the records do not hold, made by the rules code
//! ([`Real`]) in the middle of a search.
//!
//! Such a step ends a table: the rules code makes the way to it and the step itself, and says what is
//! there then. The search goes on from that board as from a new question for the same play. All that
//! is found there holds here, for the steps are the game's own.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Packed rows".

use super::{Ahead, Answer, Ask, End, Pos, SEEN, Search, Told, Turn, Why, hard, search, split};
use crate::payment::board::Board;
use crate::payment::search::plan::Plan;
use crate::payment::table::{Made, Real};

/// Real steps of a question.
pub const REALS: u8 = 32;
/// Tables one after the other.
pub const LEVELS: u8 = 4;

/// What all the tables of a question share.
pub(super) struct Run<'r> {
    real: &'r mut dyn Real,
    /// Steps it may still make, and tables that may still follow.
    left: u8,
    levels: u8,
    /// The tables so far: the same position on another one is another position.
    pub tables: u64,
    pub positions: u32,
    pub ways: u32,
}

/// [`search`], with `real` making the steps that the records do not hold. On a yes those of the way
/// that was found still stand, and `plan` goes on from the board after the last of them.
#[cold]
#[inline(never)]
pub fn search_real(ask: &Ask, plan: &mut Plan, real: &mut dyn Real) -> Told {
    let mut run = Run {
        real,
        left: REALS,
        levels: LEVELS,
        tables: 0,
        positions: 0,
        ways: 0,
    };
    let answer = deep(ask, plan, &mut run, &mut [0; SEEN]);
    Told {
        answer,
        positions: run.positions,
    }
}

/// The question `ask`, first without any open step.
fn deep(ask: &Ask, plan: &mut Plan, run: &mut Run, seen: &mut [u64]) -> Answer {
    let told = search(ask, Some(&mut *plan));
    if told.answer != Answer::Limit(Why::Open) || run.levels == 0 {
        return told.answer;
    }
    let (rows, help, none) = split(ask);
    let end = End::new(ask.seat, ask.play, help);
    run.levels -= 1;
    run.tables += 1;
    let on = (end, Ahead::new(&end, rows));
    let told = hard(ask, on, none, (seen, Some(plan)), Some(&mut *run));
    run.levels += 1;
    told.answer
}

impl Search<'_, '_> {
    /// Takes the step `t`, which the records do not hold and whose fee is paid in `q`: in every way
    /// that the rules code has for it, each searched on.
    #[cold]
    #[inline(never)]
    pub(super) fn make(&mut self, q: &Pos, t: &Turn) -> bool {
        self.path.step(t.depth, t.row, t.picks, 0);
        self.path.finish(q.s, q.units, t.depth + 1);
        let mut way_to = Plan::EMPTY;
        let told = self.run.is_none() || self.steps(self.ask, &mut way_to).is_some();
        let (Some(run), Some(out), true) = (self.run.as_deref_mut(), self.out.as_deref_mut(), told)
        else {
            self.why = self.why.or(Some(if told { Why::Open } else { Why::Uses }));
            return false;
        };
        let mut to = Board::NONE;
        (run.positions, run.ways) = (self.positions, self.ways);
        for way in 0.. {
            if run.left == 0 {
                (self.why, self.halt) = (Some(Why::Open), true);
                break;
            }
            let path = (way_to.steps(), way_to.uses());
            let made = run.real.make(self.ask, path, way, &mut to);
            if made == Made::NoWay {
                break;
            }
            run.left -= 1;
            match made {
                Made::Yes => {}
                Made::Fails => continue,
                Made::Unseen | Made::NoWay => {
                    self.why = self.why.or(Some(Why::Open));
                    break;
                }
            }
            let play = to.play();
            let ask = Ask {
                seat: &to.seat,
                state: &to.state,
                play: &play,
                taps_only: self.ask.taps_only,
            };
            match deep(&ask, out, run, self.seen) {
                Answer::Yes => {
                    self.beyond = true;
                    return true;
                }
                Answer::No => {}
                Answer::Limit(w) => self.why = self.why.or(Some(w)),
            }
            run.real.back();
        }
        (self.positions, self.ways) = (run.positions, run.ways);
        false
    }
}
