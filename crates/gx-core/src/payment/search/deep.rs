//! `gx-core::payment::search::deep`: the steps that the records do not hold, made by the rules code
//! ([`Real`]) in the middle of a search.
//!
//! Such a step ends a table: the rules code makes the way to it and the step itself, and says what is
//! there then. The search goes on from that board as from a new question for the same play. All that
//! is found there holds here, for the steps are the game's own.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Packed rows".

use gx_state::event::mana;

use super::next::{BEGUN, alone, ends};
use super::unit::{at, bits, mask_of};
use super::{Answer, Ask, Next, Pos, SEEN, Search, Told, Turn, Why, divide, hard, search};
use crate::payment::board::Board;
use crate::payment::search::plan::{Plan, Use};
use crate::payment::step::bit;
use crate::payment::table::{FEES, Made, OWN, Own, PLAIN, Real, Row, Seat, State, flag};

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

impl<'r> Run<'r> {
    /// The first table is still to come.
    pub fn new(real: &'r mut dyn Real) -> Self {
        Self {
            real,
            left: REALS,
            levels: LEVELS,
            tables: 0,
            positions: 0,
            ways: 0,
        }
    }
}

/// [`search`], with `real` making the steps that the records do not hold. On a yes those of the way
/// that was found still stand, and `plan` goes on from the board after the last of them.
#[cold]
#[inline(never)]
pub fn search_real(ask: &Ask, plan: &mut Plan, real: &mut dyn Real) -> Told {
    divide::each(ask, |ask| {
        let mut run = Run::new(&mut *real);
        let answer = deep(ask, Next::NONE, plan, &mut run, &mut [0; SEEN]);
        Told {
            answer,
            positions: run.positions,
        }
    })
}

/// The question `ask`, first without any open step.
pub(super) fn deep(
    ask: &Ask,
    next: Next,
    plan: &mut Plan,
    run: &mut Run,
    seen: &mut [u64],
) -> Answer {
    let told = if next.none() {
        search(ask, Some(&mut *plan))
    } else {
        alone(ask, next, plan)
    };
    if told.answer != Answer::Limit(Why::Open) || run.levels == 0 {
        return told.answer;
    }
    let (on, none) = ends(ask);
    run.levels -= 1;
    run.tables += 1;
    let told = hard(ask, next, on, none, (seen, Some(plan)), Some(&mut *run));
    run.levels += 1;
    told.answer
}

/// Whether an ability of `from` that can be begun before the step and be paid for after it
/// ([`Seat::begun`]) is not the same in `to`: its source may have left, or not have it any more, or it may
/// be another one now. The search does not know its row there. `s`: the position the step was made in; an
/// ability that has no use left there is not missed.
fn lost_row(from: &Ask, s: &State, to: &Board) -> bool {
    let left = |r: &Row| {
        let cell = usize::from(r.cell)
            .checked_sub(1)
            .filter(|_| !r.has(flag::ENERGY));
        cell.is_none_or(|i| at(&s.left, i) >= r.uses)
    };
    let there = |r: &&Row| from.seat.field & from.state.field & bit(r.obj) != 0;
    let mut rows = from.seat.rows().iter().filter(there);
    rows.any(|r| {
        let mut now = to.seat.rows().iter();
        from.seat.begun(r) && left(r) && !now.any(|q| like((from, s, r), (to, q)))
    })
}

/// Whether `to` has a fee that `from` has not: the types of the mana made so far were chosen without it
/// ([`Search::worse`]).
fn new_fee(from: &Ask, to: &Board) -> bool {
    let of = |t: &Seat, admits: &[u128]| {
        let (fee, n) = (t.fee, usize::from(t.fees));
        let admits: [u128; FEES] = core::array::from_fn(|i| at(admits, i));
        fee.into_iter().zip(admits).take(n)
    };
    let mut new = of(&to.seat, &to.fees);
    new.any(|f| !of(from.seat, &from.play.fees).any(|old| old == f))
}

/// Whether row `q` of the board `to` is `r` at the position `s` of `from`: the same ability of the same
/// object, there still, with the same cost to pay, the same to pick from, the same mana and as many uses.
fn like((from, s, r): (&Ask, &State, &Row), (to, q): (&Board, &Row)) -> bool {
    let (was, now) = (from.seat, &to.seat);
    let same = Row {
        obj: r.obj,
        add: r.add,
        fee: r.fee,
        pick: r.pick,
        cell: r.cell,
        ..*q
    };
    let admits = |of: &[u128], r: &Row| at(of, usize::from(r.fee).wrapping_sub(1));
    let uses = |s: &State, r: &Row| at(&s.left, usize::from(r.cell).wrapping_sub(1));
    let from_zone = |t: &Seat, r: &Row| at(&t.from, usize::from(r.pick).wrapping_sub(1));
    let (mine, picks) = (was.can_pick(r, s), now.can_pick(q, &to.state));
    let picked = |x: usize| bits(picks.into()).any(|y| at(&now.slots, y) == at(&was.slots, x));
    same == *r
        && at(&was.slots, r.obj.into()) == at(&now.slots, q.obj.into())
        && now.field & to.state.field & bit(q.obj) != 0
        && was.costs(r) == now.costs(q)
        && admits(&from.play.fees, r) == admits(&to.fees, q)
        && was.adds(r) == now.adds(q)
        && (r.cell == 0) == (q.cell == 0)
        && uses(s, r) == uses(&to.state, q)
        && (r.pick == 0) == (q.pick == 0)
        && from_zone(was, r) == from_zone(now, q)
        && mine.count_ones() == picks.count_ones()
        && bits(mine.into()).all(picked)
}

/// The rows of `to` that the first `owe` abilities under way have there, and those of them that nobody
/// uses again; `None` where one is not found.
fn under_way(
    from: (&Ask, &State),
    next: &Next,
    owe: usize,
    to: &Board,
) -> Option<([u64; BEGUN], u64)> {
    let (mut begun, mut last) = ([0; BEGUN], 0);
    for (rows, &set) in begun.iter_mut().zip(next.begun).take(owe) {
        *rows = found(from, set, to)?;
        last |= if set & next.last != 0 { *rows } else { 0 };
    }
    Some((begun, last))
}

/// The rows `set` of `from` at the position `s` as rows of `to`; `None` where one is not the same there.
fn found((from, s): (&Ask, &State), set: u64, to: &Board) -> Option<u64> {
    let mut out = 0;
    for r in bits(set).map(|i| at(&from.seat.row, i)) {
        let mut now = to.seat.rows().iter();
        out |= 1 << now.position(|q| like((from, s, &r), (to, q)))?;
    }
    Some(out)
}

/// Whether two boards are the same, whether their mana is made already or not.
fn equal(a: &Board, b: &Board) -> bool {
    let bare = |b: &Board| {
        let mut b = *b;
        (b.state.pool, b.state.spent) = ([0; mana::CELLS], [0; PLAIN]);
        (b.plain, b.plains) = (Board::NONE.plain, 0);
        // Those after the last object say nothing.
        for slot in b.seat.slots.iter_mut().skip(b.seat.objs.into()) {
            *slot = 0;
        }
        b
    };
    Stock::of(a).same(&Stock::of(b)) && bare(a) == bare(b)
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
    /// that the rules code has for it with the types that the path names, each searched on.
    #[cold]
    #[inline(never)]
    pub(super) fn make(&mut self, q: &Pos, t: &Turn) -> bool {
        self.path.finish(q.s, q.units, t.depth + 1);
        // The rules code would begin again what is under way.
        if self.next.under_way(q.owe) {
            self.why = self.why.or(Some(Why::Open));
            return false;
        }
        let mut way_to = Plan::EMPTY;
        let told = self.run.is_none() || self.steps(self.ask, &mut way_to).is_some();
        let (Some(run), true) = (self.run.as_deref_mut(), told) else {
            self.why = self.why.or(Some(if told { Why::Open } else { Why::Uses }));
            return false;
        };
        (run.positions, run.ways) = (self.positions, self.ways);
        for way in 0.. {
            let mut there = None;
            let mut came = self.go_on(&way_to, way, (false, &mut there), q.owe);
            // The step may have taken plain sources away, or put others in their place: their mana was
            // to be made before it.
            if let (Came::Not, Some(_)) = (&came, &there) {
                match way_to.floats(self.ask) {
                    Some(all) if all.m != way_to.m => {
                        came = self.go_on(&all, way, (true, &mut there), q.owe);
                    }
                    Some(_) => {}
                    None => self.why = self.why.or(Some(Why::Uses)),
                }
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
    /// there. `there`: the board that is there then. `again`: that is known of the step without the plain
    /// mana that `path` makes before it. `owe`: how many of the abilities under way are so after it.
    fn go_on(
        &mut self,
        path: &Plan,
        way: u16,
        (again, there): (bool, &mut Option<Board>),
        owe: u8,
    ) -> Came {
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
        let had = there.replace(to);
        let less = |had: &Board| Stock::of(&to).units() < Stock::of(had).units();
        match made {
            Made::Yes if had.as_ref().is_some_and(|h| equal(h, &to)) => {
                run.real.back();
                return Came::Not;
            }
            // To make a part of it before is a way too, and one that is not tried; and with less mana the
            // step is another one, so that nobody knows what it takes away.
            Made::Yes if had.as_ref().is_some_and(|h| units > 1 || less(h)) => {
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
        let (mut own, mut play) = ([Own::default(); OWN], to.play());
        if let Some(n) = self.ask.play.split.and_then(|s| s.field) {
            play = play.divided(n, &mut own);
        }
        let ask = Ask {
            seat: &to.seat,
            state: &to.state,
            play: &play,
            taps_only: self.ask.taps_only,
        };
        let (from, owe) = ((self.ask, &self.path.last), usize::from(owe));
        let Some((begun, last)) = under_way(from, &self.next, owe, &to) else {
            self.why = self.why.or(Some(Why::Open));
            run.real.back();
            return Came::Not;
        };
        let next = Next {
            first: None,
            begun: begun.get(..owe).unwrap_or(&[]),
            fresh: self.next.fresh && owe == self.next.begun.len(),
            last,
        };
        match deep(&ask, next, out, run, self.seen) {
            Answer::Yes => {
                self.beyond = true;
                return Came::Paid;
            }
            Answer::No if lost_row(self.ask, &self.path.last, &to) || new_fee(self.ask, &to) => {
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
