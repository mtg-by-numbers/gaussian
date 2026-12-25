//! `gx-core::payment::search::deep`: the steps that the records do not hold, made by the rules code
//! ([`Real`]) in the middle of a search.
//!
//! Such a step ends a table: the rules code makes the way to it and the step itself, and says what is
//! there then. The search goes on from that board as from a new question for the same play. All that
//! is found there holds here, for the steps are the game's own.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Packed rows".

use gx_state::event::mana;

use super::unit::{at, bits};
use super::{Ahead, Answer, Ask, End, Pos, SEEN, Search, Told, Turn, Why, hard, search, split};
use crate::payment::board::Board;
use crate::payment::search::plan::Plan;
use crate::payment::step::bit;
use crate::payment::table::{Made, PLAIN, Plain, Real, Row, State, how};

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

/// Whether an ability of `from` that can be begun and be paid for later ([`Seat::begun`]) has no source
/// in `to` any more: the search doesn't know its row there.
fn lost_row(from: &Ask, to: &Board) -> bool {
    let slot = |r: &Row| at(&from.seat.slots, r.obj.into());
    let there = |s: u16| {
        let mut on = bits((to.seat.field & to.state.field).into());
        on.any(|i| at(&to.seat.slots, i) == s)
    };
    let mut rows = from.seat.rows().iter().filter(|r| from.seat.begun(r));
    rows.any(|r| bit(r.obj) & from.state.field != 0 && !there(slot(r)))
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
        let (Some(run), true) = (self.run.as_deref_mut(), told) else {
            self.why = self.why.or(Some(if told { Why::Open } else { Why::Uses }));
            return false;
        };
        (run.positions, run.ways) = (self.positions, self.ways);
        for way in 0.. {
            // Plain mana that the step takes away has to be made before it, if it is needed: each
            // amount of it is tried.
            let (mut float, mut lost) = ([0u8; PLAIN], [0u8; PLAIN]);
            loop {
                match self.go_on(&way_to, way, &float, &mut lost) {
                    Came::Paid => return true,
                    Came::Not => {}
                    Came::Stops => {
                        if let Some(run) = &self.run {
                            (self.positions, self.ways) = (run.positions, run.ways);
                        }
                        return false;
                    }
                }
                if !next(&mut float, &lost) {
                    break;
                }
            }
        }
        false
    }

    /// Makes the way `path` to an open step and the step in its `way`-th way, `float` tapped for before
    /// it, and searches on from there. `lost`: what plain mana the step takes away.
    fn go_on(
        &mut self,
        path: &Plan,
        way: u16,
        float: &[u8; PLAIN],
        lost: &mut [u8; PLAIN],
    ) -> Came {
        let (Some(run), Some(out)) = (self.run.as_deref_mut(), self.out.as_deref_mut()) else {
            return Came::Stops;
        };
        if run.left == 0 {
            (self.why, self.halt) = (Some(Why::Open), true);
            return Came::Stops;
        }
        let Some(path) = path.floats(self.ask, float) else {
            self.why = self.why.or(Some(Why::Uses));
            return Came::Not;
        };
        let mut to = Board::NONE;
        let made = run
            .real
            .make(self.ask, (path.steps(), path.uses()), way, &mut to);
        if made == Made::NoWay {
            return Came::Stops;
        }
        run.left -= 1;
        match made {
            Made::Yes => {}
            Made::Fails => return Came::Not,
            Made::Unseen | Made::NoWay => {
                self.why = self.why.or(Some(Why::Open));
                return Came::Stops;
            }
        }
        if float.iter().all(|&n| n == 0) {
            *lost = less(self.ask, &path, &to);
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
                return Came::Paid;
            }
            Answer::No if lost_row(self.ask, &to) => self.why = self.why.or(Some(Why::Open)),
            Answer::No => {}
            Answer::Limit(w) => self.why = self.why.or(Some(w)),
        }
        run.real.back();
        Came::Not
    }
}

/// What came of an open step.
enum Came {
    /// The play is paid after it.
    Paid,
    /// Not in this way.
    Not,
    /// In no way after this one either.
    Stops,
}

/// The next amounts, each at most what `lost` has; `false` after the last.
fn next(float: &mut [u8; PLAIN], lost: &[u8; PLAIN]) -> bool {
    for (f, &most) in float.iter_mut().zip(lost) {
        if *f < most {
            *f += 1;
            return true;
        }
        *f = 0;
    }
    false
}

/// The units of each kind of plain mana that `from` has after the way `path`, and `to` no longer.
fn less(from: &Ask, path: &Plan, to: &Board) -> [u8; PLAIN] {
    let mut out = [0; PLAIN];
    let left = |p: &[Plain], s: &State, i: usize| at(p, i).n.saturating_sub(at(&s.spent, i));
    for (i, (o, p)) in out.iter_mut().zip(from.play.plain).enumerate() {
        let used = path.uses().iter().filter(|u| usize::from(u.from) == i + 1);
        let used: u16 = used.map(|u| mana::count(u.word)).sum();
        // Units of the way itself whose type is open are beside the plain mana there.
        let open = path.steps().iter().map(|m| {
            let y = from.seat.adds(&at(&from.seat.row, m.row.into())).copied();
            let y = y.filter(|y| (y.key, y.mask & !how::BITS) == (p.key, p.mask));
            let n = y.filter(|_| p.mask.count_ones() > 1).map_or(0, |y| y.n);
            u16::from(n.saturating_sub(m.types.iter().sum()))
        });
        let had = u16::from(left(from.play.plain, from.state, i)) + open.sum::<u16>();
        let had = had.saturating_sub(used);
        let now = to.plain.iter().enumerate().take(to.plains.into());
        let same = now.filter(|(_, n)| (n.key, n.mask) == (p.key, p.mask));
        let has: u16 = same
            .map(|(j, _)| u16::from(left(&to.plain, &to.state, j)))
            .sum();
        *o = had.saturating_sub(has).min(255) as u8;
    }
    out
}
