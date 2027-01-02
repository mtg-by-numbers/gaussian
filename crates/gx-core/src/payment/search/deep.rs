//! `gx-core::payment::search::deep`: the steps that the records do not hold, made by the rules code
//! ([`Real`]) in the middle of a search.
//!
//! Such a step ends a table: the rules code makes the way to it and the step itself, and says what is
//! there then. The search goes on from that board as from a new question for the same play. All that
//! is found there holds here, for the steps are the game's own.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Packed rows".

use gx_state::event::mana;

use super::eased::or_eased;
use super::known::{self, Known};
use super::next::{BEGUN, alone, ends};
use super::unit::{at, bits, mask_of};
use super::{Answer, Ask, Next, Pos, SEEN, Search, Told, Turn, Why, divide, hard, search, set_up};
use crate::payment::board::Board;
use crate::payment::search::plan::{Path, Plan, Use};
use crate::payment::step::bit;
use crate::payment::table::{
    FEES, Made, OWN, Own, PLAIN, Real, Row, Seat, Set, State, Step, Yield, flag,
};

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
    /// The step to make first on the next table.
    begin: Option<Begin>,
    /// The steps that stand: those of the way that was found.
    stand: u8,
    /// The boards after real steps that do not pay.
    known: Known,
}

/// An open step of a way: the position with its cost paid, and the way up to it.
#[derive(Clone, Copy)]
pub(super) struct Begin {
    q: Pos,
    t: Turn,
    /// The types of its mana.
    types: u8,
    path: Path,
}

impl Begin {
    /// A name for it: the same step with other types is another one.
    fn key(q: &Pos, t: &Turn, types: u8) -> u64 {
        let step = u64::from(types) << 40 | u64::from(t.row) << 32 | u64::from(t.picks);
        (q.hash() ^ step.wrapping_mul(0xd6e8_feb8_6659_fd93)).max(1)
    }
}

/// The open step that the search begins with. Real steps are few, and most orders make many that lead
/// nowhere. So all but those that say nothing of their mana are first taken as if the records held them,
/// and where the play could be paid then, the first open step on that way is the one. It is only a guess:
/// what the rules code makes of it decides, and all other ways are searched after it as they would be.
///
/// A way with more open steps than `levels`, the tables that may follow, is looked for only where there is no
/// other: it can be made only if some of its steps are no longer open once the first ones are made.
#[cold]
#[inline(never)]
fn guess(ask: &Ask, next: Next, levels: u8) -> Option<Begin> {
    match guess_in(ask, next, levels) {
        Err(Some(Why::Open)) => guess_in(ask, next, u8::MAX).ok(),
        found => found.ok(),
    }
}

/// [`guess`] with at most `open` open steps; what was left out where there is none.
fn guess_in(ask: &Ask, next: Next, open: u8) -> Result<Begin, Option<Why>> {
    let (on, _) = ends(ask, next.gone);
    let mut seen = [0; SEEN];
    let (mut search, pos) = set_up(ask, next, on, (&mut seen, None), None).ok_or(None)?;
    // Whether a pool has room for it all is seen when the way is made.
    (search.guess, search.open, search.tight) = (Some(open), false, None);
    let found = search.go(&pos, 0);
    search.begin.filter(|_| found).ok_or(search.why)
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
            begin: None,
            stand: 0,
            known: Known::NONE,
        }
    }
}

/// [`search`], with `real` making the steps that the records do not hold. On a yes those of the way
/// that was found still stand, and `plan` goes on from the board after the last of them.
#[cold]
#[inline(never)]
pub fn search_real(ask: &Ask, plan: &mut Plan, real: &mut dyn Real) -> Told {
    divide::each(ask, |ask| settled(ask, Next::NONE, plan, &mut *real))
}

/// The question `ask`, all its parts settled, for a way that holds `next`. The steps of an eased play, for which
/// there is no plan, never stand.
pub(super) fn settled(ask: &Ask, next: Next, plan: &mut Plan, real: &mut dyn Real) -> Told {
    let mut run = Run::new(real);
    or_eased(ask, Some(plan), |ask, plan| {
        let (before, bare) = (run.positions, plan.is_none());
        let mut own = Plan::EMPTY;
        let plan = plan.unwrap_or(&mut own);
        let answer = deep(ask, next, plan, &mut run, &mut [0; SEEN]);
        if bare {
            (0..run.stand).for_each(|_| run.real.back());
        }
        Told {
            answer,
            positions: run.positions - before,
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
    if ask.play.own.contains(&Own::NEVER) {
        return Answer::No;
    }
    let told = if next.none() && next.gone == 0 {
        search(ask, Some(&mut *plan))
    } else {
        alone(ask, next, plan)
    };
    if told.answer != Answer::Limit(Why::Open) || run.levels == 0 {
        return told.answer;
    }
    run.begin = guess(ask, next, run.levels);
    let (on, none) = ends(ask, next.gone);
    run.levels -= 1;
    run.tables += 1;
    let told = hard(ask, next, on, none, (seen, Some(plan)), Some(&mut *run));
    run.levels += 1;
    told.answer
}

/// [`deep`] on the board `b` of `ask`, which a real step led to; a no that was found for it before is not looked for
/// again. What the way to the board left out is for the caller to ask.
fn once(
    ask: &Ask,
    next: Next,
    b: &Board,
    (plan, run, seen): (&mut Plan, &mut Run, &mut [u64]),
) -> Answer {
    let split = ask.play.split.and_then(|s| s.field);
    let mark = if forgets() { 0 } else { run.real.mark() };
    let key = (mark != 0).then(|| known::key(b, &next, split, mark));
    if key.is_some_and(|k| run.known.has(k)) {
        return Answer::No;
    }
    let answer = deep(ask, next, plan, run, seen);
    if let (Some(k), Answer::No) = (key, answer) {
        run.known.put(k);
    }
    answer
}

/// The objects of `to` that have left, one of `could` each: those of `from` that can have an ability begun
/// before they left and not yet paid for.
fn gone((from, could): (&Ask, Set), to: &Board) -> Set {
    let slot = |x: usize| at(&from.seat.slots, x);
    let mine = |&y: &usize| bits(could.into()).any(|x| slot(x) == at(&to.seat.slots, y));
    let left = to.seat.field & !to.state.field;
    bits(left.into()).filter(mine).fold(0, |s, y| s | 1 << y)
}

/// Whether an ability of one of `could` that can be begun before the step and be paid for after it
/// ([`Seat::begun`]) is not the same in `to`: its source may not have it any more, it may be another one
/// now, or its source has left and the board does not say so ([`gone`]). The search does not know its row
/// there. `s`: the position the step was made in; an ability that has no use left there is not missed. Nor is
/// one that is a part of a row there, which adds other types too: it was under way ([`Next::begun`]) and is done.
fn lost_row((from, could): (&Ask, Set), s: &State, to: (&Board, Set)) -> bool {
    let left = |r: &Row| {
        let cell = usize::from(r.cell)
            .checked_sub(1)
            .filter(|_| !r.has(flag::ENERGY));
        cell.is_none_or(|i| at(&s.left, i) >= r.uses)
    };
    let mut rows = from.seat.rows().iter();
    rows.any(|r| {
        let mut now = to.0.seat.rows().iter();
        could & bit(r.obj) != 0
            && from.seat.begun(r)
            && left(r)
            && !now.any(|q| like((from, s, r), (to, q), true))
    })
}

/// Whether a row that can be used at the position `s` of `from`, where a step was made, is not the same in `to`: then
/// a way that uses it before that step is another one than the same way with the step first.
fn turned((from, s): (&Ask, &State), to: (&Board, Set)) -> bool {
    let mut rows = from.seat.rows().iter();
    rows.any(|r| {
        let mut now = to.0.seat.rows().iter();
        from.seat.can(r, s) && !now.any(|q| like((from, s, r), (to, q), true))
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
/// object, there still or one of `gone`, with the same cost to pay, the same to pick from, the same mana
/// and as many uses. `part`: `q` may be `r` and the same for other types beside it.
fn like(
    (from, s, r): (&Ask, &State, &Row),
    ((to, gone), q): ((&Board, Set), &Row),
    part: bool,
) -> bool {
    let (was, now) = (from.seat, &to.seat);
    let (own, adds) = (was.adds(r).copied(), now.adds(q).copied());
    let less = own.zip(adds).map(|(r, q)| Yield {
        mask: q.mask & r.mask,
        ..q
    });
    let part = part && less.is_some() && less == own;
    let same = Row {
        obj: r.obj,
        ability: if part { r.ability } else { q.ability },
        add: r.add,
        fee: r.fee,
        pick: r.pick,
        cell: r.cell,
        flags: if r.near_flags() == q.near_flags() {
            r.flags
        } else {
            q.flags
        },
        ..*q
    };
    let admits = |of: &[u128], r: &Row| at(of, usize::from(r.fee).wrapping_sub(1));
    let uses = |s: &State, r: &Row| at(&s.left, usize::from(r.cell).wrapping_sub(1));
    let from_zone = |t: &Seat, r: &Row| at(&t.from, usize::from(r.pick).wrapping_sub(1));
    let (mine, picks) = (was.can_pick(r, s), now.can_pick(q, &to.state));
    let picked = |x: usize| bits(picks.into()).any(|y| at(&now.slots, y) == at(&was.slots, x));
    same == *r
        && at(&was.slots, r.obj.into()) == at(&now.slots, q.obj.into())
        && now.field & (to.state.field | gone) & bit(q.obj) != 0
        && was.costs(r) == now.costs(q)
        && admits(&from.play.fees, r) == admits(&to.fees, q)
        && (part || own == adds)
        && (r.cell == 0) == (q.cell == 0)
        && uses(s, r) == uses(&to.state, q)
        && (r.pick == 0) == (q.pick == 0)
        && from_zone(was, r) == from_zone(now, q)
        && mine.count_ones() == picks.count_ones()
        && bits(mine.into()).all(picked)
}

/// The rows of `to` that the first `owe` abilities under way have there, those beside them
/// ([`Next::beside`]), and those of them that nobody uses again; `None` where one is not found.
fn under_way(
    from: (&Ask, &State),
    next: &Next,
    owe: usize,
    to: (&Board, Set),
) -> Option<([[u64; BEGUN]; 2], u64)> {
    let ([mut begun, mut beside], mut last) = ([[0; BEGUN]; 2], 0);
    for (rows, &set) in begun.iter_mut().zip(next.begun).take(owe) {
        *rows = found(from, set, to)?;
        last |= if set & next.last != 0 { *rows } else { 0 };
    }
    for (rows, &set) in beside.iter_mut().zip(next.beside).take(owe) {
        *rows = found(from, set, to)?;
    }
    Some(([begun, beside], last))
}

/// The rows `set` of `from` at the position `s` as rows of `to`; `None` where one is not the same there.
fn found((from, s): (&Ask, &State), set: u64, to: (&Board, Set)) -> Option<u64> {
    let mut out = 0;
    for r in bits(set).map(|i| at(&from.seat.row, i)) {
        let mut now = to.0.seat.rows().iter();
        out |= 1 << now.position(|q| like((from, s, &r), (to, q), false))?;
    }
    Some(out)
}

/// Engine point (CR 601.2g, wrong): a step that is taken now has the mana of plain sources made before it.
fn later_first() -> bool {
    gx_state::mutant::on("pay-window-step-taken-after-the-lands")
}

/// Engine point (CR 605.3b, wrong): a step is made again, and a board searched again, that are known to lead nowhere.
fn forgets() -> bool {
    gx_state::mutant::on("real-board-searched-twice")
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
    /// Notes the open step `t` of a way that was found, its cost paid in `q` with the first `m` uses of
    /// mana and its own mana of `types`. The first one on the way is noted last.
    pub(super) fn begins(&mut self, q: &Pos, t: &Turn, (m, types): (usize, u8)) {
        if self.guess.is_some() && t.open {
            let (q, t, mut path) = (*q, *t, self.path);
            path.m = m;
            self.begin = Some(Begin { q, t, types, path });
        }
    }

    /// Makes the step to begin with, if there is one, and searches on from there.
    pub(super) fn begin(&mut self) -> bool {
        let first = self.run.as_mut().and_then(|r| r.begin.take());
        let Some(Begin { q, t, types, path }) = first else {
            return false;
        };
        self.path = path;
        let paid = self.make(&q, &t, types);
        if !paid {
            (self.path, self.tried) = (Path::EMPTY, Begin::key(&q, &t, types));
        }
        paid
    }

    /// Takes the step `t`, which the records do not hold and whose fee is paid in `q`: in every way
    /// that the rules code has for it with the `types` of its mana, which the path names too, each searched
    /// on.
    #[cold]
    #[inline(never)]
    pub(super) fn make(&mut self, q: &Pos, t: &Turn, types: u8) -> bool {
        if self.tried != 0 && self.tried == Begin::key(q, t, types) {
            return false;
        }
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
        let far = at(&self.seat.row, t.row.into()).far();
        let after = (q.owe, self.end.first & !q.left, far);
        for way in 0.. {
            let mut there = None;
            let mut came = self.go_on(&way_to, way, (false, &mut there), after);
            // The step may have taken plain sources away, or put others in their place: their mana was
            // to be made before it. Nothing is made before a step that is taken now.
            let now = self.next.first.is_some() && t.depth == 0 && !later_first();
            let now = now || there.is_some_and(|b| self.same_plain(&way_to, &b, far));
            if let (Came::Not, Some(_), false) = (&came, &there, now) {
                match way_to.floats(self.ask) {
                    Some(all) if all.m != way_to.m => {
                        came = self.go_on(&all, way, (true, &mut there), after);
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

    /// Whether the last step, which `path` led to and after which `to` was there, comes to the same with all plain
    /// mana made before it: there is none to make, or `path` makes none, all of it is still there on `to`, and
    /// neither the step nor anything else looks at it. `far`: the step does more to others alone ([`Row::far`]).
    fn same_plain(&self, path: &Plan, to: &Board, far: bool) -> bool {
        let Some(run) = self.run.as_ref().filter(|_| !forgets()) else {
            return false;
        };
        let Step {
            sources: [had, has],
            fixed,
        } = run.real.last();
        let mine = self.ask.play.plain.iter().take(had);
        let there = to.plain.iter().take(has.min(to.plains.into()));
        mine.len() == 0
            || (far || fixed)
                && path
                    .uses()
                    .iter()
                    .all(|u| u.from == 0 || usize::from(u.from) > had)
                && mine.eq(there)
                && to.state.spent == self.ask.state.spent
                && self.seat.tap_open | to.seat.tap_open == 0
    }

    /// Makes the way `path` to an open step and the step in its `way`-th way, and searches on from
    /// there. `there`: the board that is there then. `again`: that is known of the step without the plain
    /// mana that `path` makes before it. `owe`: how many of the abilities under way are so after it;
    /// `could`: the objects with abilities that can have been begun before it. `far`: whether the step is of a row
    /// that does more to others alone ([`Row::far`]).
    fn go_on(
        &mut self,
        path: &Plan,
        way: u16,
        (again, there): (bool, &mut Option<Board>),
        (owe, could, far): (u8, Set, bool),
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
            .make(self.ask, (path.steps(), path.uses()), way, owe, &mut to);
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
        let gone = gone((self.ask, could), &to);
        let Some(([begun, beside], last)) = under_way(from, &self.next, owe, (&to, gone)) else {
            self.why = self.why.or(Some(Why::Open));
            run.real.back();
            return Came::Not;
        };
        let next = Next {
            first: None,
            begun: begun.get(..owe).unwrap_or(&[]),
            beside: beside.get(..owe).unwrap_or(&[]),
            fresh: self.next.fresh && owe == self.next.begun.len(),
            last,
            gone,
        };
        match once(&ask, next, &to, (out, run, self.seen)) {
            Answer::Yes => {
                run.stand += 1;
                self.beyond = true;
                return Came::Paid;
            }
            Answer::No
                if lost_row((self.ask, could), from.1, (&to, gone))
                    || far && turned(from, (&to, gone))
                    || new_fee(self.ask, &to) =>
            {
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
