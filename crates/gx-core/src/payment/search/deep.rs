//! `gx-core::payment::search::deep`: the steps that the records do not hold, made by the rules code
//! ([`Real`]) in the middle of a search.
//!
//! Such a step ends a table: the rules code makes the way to it and the step itself, and says what is
//! there then. The search goes on from that board as from a new question for the same play. All that
//! is found there holds here, for the steps are the game's own.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Packed rows".

use gx_state::event::mana;

use super::unit::{at, mask_of};
use super::{Ahead, Answer, Ask, End, Pos, SEEN, Search, Told, Turn, Why, hard, search, split};
use crate::payment::board::Board;
use crate::payment::search::plan::{Plan, Use};
use crate::payment::step::bit;
use crate::payment::table::{Made, PLAIN, Real, Row, Seat, State, flag};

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
    let end = End::new(ask, help);
    run.levels -= 1;
    run.tables += 1;
    let on = (end, Ahead::new(&end, rows));
    let told = hard(ask, on, none, (seen, Some(plan)), Some(&mut *run));
    run.levels += 1;
    told.answer
}

/// Whether an ability of `from` that can be begun before the step and be paid for after it
/// ([`Seat::begun`]) is not the same in `to`: its source may have left, or not have it any more, or its
/// cost may be another one. The search does not know its row there. One that has no use left at `s`, before
/// the step, is not missed.
fn lost_row(from: &Ask, s: &State, to: &Board) -> bool {
    let there = |t: &Seat, s: &State, r: &Row| t.field & s.field & bit(r.obj) != 0;
    let like = |r: &Row, q: &Row| {
        let same = Row {
            obj: r.obj,
            add: r.add,
            fee: r.fee,
            pick: r.pick,
            cell: r.cell,
            ..*q
        };
        at(&from.seat.slots, r.obj.into()) == at(&to.seat.slots, q.obj.into())
            && same == *r
            && from.seat.costs(r) == to.seat.costs(q)
            && there(&to.seat, &to.state, q)
    };
    let left = |r: &Row| {
        let cell = usize::from(r.cell)
            .checked_sub(1)
            .filter(|_| !r.has(flag::ENERGY));
        cell.is_none_or(|i| at(&s.left, i) >= r.uses)
    };
    let mut rows = from
        .seat
        .rows()
        .iter()
        .filter(|r| from.seat.begun(r) && left(r));
    rows.any(|r| there(from.seat, from.state, r) && !to.seat.rows().iter().any(|q| like(r, q)))
}

/// The mana of the pool and of plain sources on a board: key without its type, the types a unit can
/// have, how many.
#[derive(Clone, Copy)]
struct Stock {
    kind: [(u16, u8, u16); mana::CELLS + PLAIN],
    n: usize,
}

impl Stock {
    fn of(b: &Board) -> Self {
        let mut all = Self {
            kind: [(0, 0, 0); mana::CELLS + PLAIN],
            n: 0,
        };
        for &c in &b.state.pool {
            let k = mana::key_of(c);
            let bare = mana::key(mana::class(k), 0, mana::attr(k));
            all.put(bare, mask_of(c), mana::count(c));
        }
        let plain = b.plain.iter().zip(&b.state.spent).take(b.plains.into());
        for (p, &spent) in plain {
            all.put(p.key, p.mask, p.n.saturating_sub(spent).into());
        }
        all
    }

    fn put(&mut self, key: u16, mask: u8, n: u16) {
        if n == 0 {
            return;
        }
        let same = |k: &(u16, u8, u16)| (k.0, k.1) == (key, mask);
        let mine = self.kind.iter().take(self.n).position(same);
        if let Some(k) = self.kind.get_mut(mine.unwrap_or(self.n)) {
            *k = (key, mask, k.2 + n);
            self.n += usize::from(mine.is_none());
        }
    }

    fn units(&self) -> u32 {
        self.kind.iter().map(|k| u32::from(k.2)).sum()
    }

    /// Whether `to` is the same mana.
    fn same(&self, to: &Self) -> bool {
        let mut mine = self.kind.iter().take(self.n);
        self.units() == to.units() && mine.all(|k| to.kind.contains(k))
    }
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
            let mut there = None;
            let mut came = self.go_on(&way_to, way, (false, &mut there));
            // The step may have taken plain sources away, or put others in their place: their mana was
            // to be made before it.
            if let (Came::Not, Some(_)) = (&came, there)
                && let Some(all) = way_to.floats(self.ask)
            {
                came = self.go_on(&all, way, (true, &mut there));
            }
            match came {
                Came::Paid => return true,
                Came::Not => {}
                Came::Stops => {
                    if let Some(run) = &self.run {
                        (self.positions, self.ways) = (run.positions, run.ways);
                    }
                    return false;
                }
            }
        }
        false
    }

    /// Makes the way `path` to an open step and the step in its `way`-th way, and searches on from
    /// there. `there`: the mana that is there then. `again`: that is known of the step without the plain
    /// mana that `path` makes before it; the same mana with it is the same board.
    fn go_on(&mut self, path: &Plan, way: u16, (again, there): (bool, &mut Option<Stock>)) -> Came {
        let (Some(run), Some(out)) = (self.run.as_deref_mut(), self.out.as_deref_mut()) else {
            return Came::Stops;
        };
        if run.left == 0 {
            (self.why, self.halt) = (Some(Why::Open), true);
            return Came::Stops;
        }
        let mut to = Board::NONE;
        let made = run
            .real
            .make(self.ask, (path.steps(), path.uses()), way, &mut to);
        if made == Made::NoWay && !again {
            return Came::Stops;
        }
        run.left -= 1;
        let floats = path.uses().iter().filter(|u| u.at == Use::FLOAT);
        let units: u16 = floats.map(|u| mana::count(u.word)).sum();
        let now = Stock::of(&to);
        let had = there.replace(now);
        match made {
            Made::Yes if had.is_some_and(|h| h.same(&now)) => {
                run.real.back();
                return Came::Not;
            }
            // To make a part of it before is a way too, and one that is not tried; and with less mana the
            // step is another one, so that nobody knows what it takes away.
            Made::Yes if had.is_some_and(|h| units > 1 || now.units() < h.units()) => {
                self.why = self.why.or(Some(Why::Open));
            }
            Made::Yes => {}
            Made::Fails if !again => {
                *there = None;
                return Came::Not;
            }
            _ => {
                self.why = self.why.or(Some(Why::Open));
                return if again { Came::Not } else { Came::Stops };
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
                return Came::Paid;
            }
            Answer::No if lost_row(self.ask, &self.path.last, &to) => {
                self.why = self.why.or(Some(Why::Open))
            }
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
