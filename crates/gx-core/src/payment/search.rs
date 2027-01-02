//! `gx-core::payment::search`: whether a cost can be paid, and how, from packed records (CR 601.2g,
//! 601.2h, 602.2b, 605.3a, 118.3).
//!
//! [`search`] answers a [`Ask`] with yes and a [`Plan`], no, or limit. It knows no card, no store
//! and no event: only the rows of a seat, the position and the play ([`super::table`]).
//!
//! 1. What the pool and the plain sources pay is seen without a search ([`end`]), and so is what no
//!    use of any row can make payable.
//! 2. Otherwise depth first: use a row, with what its cost picks and the mana that pays its fee; at
//!    every position first ask whether the end is paid. A position seen is not searched again, and
//!    one that a proven bound rules out is not searched at all.
//!
//! Three things keep the ways few, and lose none ([`unit`], [`like`]): units that pay the same here
//! are one kind, and a pip takes the unit that can do the least; of objects that are alike the first
//! is used; a row whose use takes nothing from anything else is used at once.
//!
//! A step that is not in the records is left out by [`search`]. [`search_real`] has the rules code make
//! it ([`deep`]) and goes on from the board there is then, which has another table. [`search_next`] asks
//! about the ways that begin with one step, in a payment that has abilities under way.
//!
//! **Limit is not no.** Where the search stops early, or leaves a step out, the answer is
//! [`Answer::Limit`] with the reason.
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md), "Packed rows".

use gx_state::event::mana;

use super::step::{May, bit};
use super::table::{Feeds, OBJS, OWN, PLAIN, Play, ROWS, Row, Seat, Set, State, flag, how};

mod ahead;
mod deep;
mod divide;
mod eased;
mod end;
mod fit;
mod known;
mod like;
mod next;
mod plan;
mod unit;

pub use deep::{LEVELS, REALS, search_real};
pub use next::{BEGUN, First, Next, search_next};
pub use plan::{Move, Plan, STEPS, USES, Use};

use ahead::Ahead;
use deep::Run;
use eased::or_eased;
use end::End;
use fit::{There, serves};
use like::Like;
use unit::{Bill, Bills, GROUPS, Gain, KINDS, Kinds, NONE, TOTAL, at, bits, group, mask_of};

/// Positions of a question.
pub const POSITIONS: usize = 1_000;
/// Ways to take a step that a question looks at.
const WAYS: u32 = 16 * POSITIONS as u32;
/// Places for the positions seen, more than there are positions.
const SEEN: usize = 1_024;

/// A question: can `play` be paid from `state`?
#[derive(Clone, Copy, Debug)]
pub struct Ask<'a> {
    /// The rows of the payer.
    pub seat: &'a Seat,
    /// The position.
    pub state: &'a State,
    /// What is to be paid.
    pub play: &'a Play<'a>,
    /// Only rows whose whole cost is their own tap ([`Row::only_taps`]) may be used.
    pub taps_only: bool,
}

/// Why there is no answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// The table does not hold all rows ([`Seat::full`]).
    Table,
    /// The play or a row has more of something than the search takes.
    Size,
    /// A step is not in the records, and the rules code did not make it: it was not asked to, may
    /// not look, or had made [`REALS`].
    Open,
    /// [`POSITIONS`], or too many ways between them.
    Positions,
    /// [`STEPS`].
    Steps,
    /// The plan has more than [`USES`] different uses of mana.
    Uses,
    /// The way found has more different mana in the pool at once than a [`State`] holds.
    Pool,
}

/// What the search says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// It can be paid.
    Yes,
    /// It can't, whatever is done.
    No,
    /// Not known: the play is offered, and automatic payment asks, or takes a heavier plan.
    Limit(Why),
}

/// What was found, and at what cost.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Told {
    /// The answer.
    pub answer: Answer,
    /// The positions searched; 0 where the plain mana or a bound settled it.
    pub positions: u32,
}

/// Whether `ask` can be paid. On a yes, `plan` is how.
pub fn search(ask: &Ask, mut plan: Option<&mut Plan>) -> Told {
    divide::each(ask, |ask| or_eased(ask, plan.as_deref_mut(), one_way))
}

/// [`search`] with every part of its own cost settled.
fn one_way(ask: &Ask, plan: Option<&mut Plan>) -> Told {
    let told = |answer| Told {
        answer,
        positions: 0,
    };
    if ask.play.own.len() > OWN || ask.play.plain.len() > PLAIN {
        return told(Answer::Limit(Why::Size));
    }
    let (rows, help, none) = split(ask);
    let end = End::new(ask, help, 0);
    let (there, units) = plain(ask);
    let paid = end.paid(ask.state, there);
    if paid && plan.is_none() && !crowded(ask, 0) {
        return told(Answer::Yes);
    }
    if !paid && rows == 0 {
        return told(none);
    }
    let ahead = Ahead::new(&end, rows);
    if !paid && !open_ahead(&ahead, &end, ask.state) && !ahead.hope(&end, ask.state, there, units) {
        return told(none);
    }
    let on = (end, ahead);
    if paid {
        hard(ask, Next::NONE, on, none, (&mut [], plan), None)
    } else {
        hard(ask, Next::NONE, on, none, (&mut [0; SEEN], plan), None)
    }
}

/// The rows that may be used, those that help at the end, and what it means when nothing pays.
fn split(ask: &Ask) -> (u64, u64, Answer) {
    let (mut rows, mut help, mut odd, mut open) = (0, 0, false, false);
    for (i, r) in ask.seat.rows().iter().enumerate() {
        let helps = |y: &super::table::Yield| y.mask & how::BITS == how::HELP;
        if ask.seat.adds(r).is_some_and(helps) {
            let one = ask.seat.adds(r).is_some_and(|y| y.n == 1);
            if ask.play.help >> i & 1 == 0 {
                // It helps another play.
            } else if !one || !r.only_taps() || r.life != 0 {
                odd = true;
            } else if ask.seat.open(r, 0) {
                // Its tap does more than the records say.
                open |= ask.seat.can(r, ask.state);
            } else {
                help |= 1 << i;
            }
        } else if !ask.taps_only || r.only_taps() {
            rows |= 1 << i;
        }
    }
    let none = if ask.seat.full != 0 {
        Answer::Limit(Why::Table)
    } else if odd || matches!(ask.play.feeds(ask.seat), Feeds::More) {
        Answer::Limit(Why::Size)
    } else if open {
        Answer::Limit(Why::Open)
    } else {
        Answer::No
    };
    (rows, help, none)
}

/// The mana of the pool and the plain sources as the total sees it, and how many units it is.
fn plain(ask: &Ask) -> (There, u32) {
    let bill = Bill::new(ask.play.total, 0, ask.play.admit);
    let (mut there, mut units) = (There::EMPTY, 0);
    each_unit(ask, |key, mask, n| {
        there.add(serves(bill.reach(key, mask)), n);
        units += u32::from(n);
    });
    (there, units)
}

/// Every kind of unit of the pool and of the plain sources that is left.
fn each_unit(ask: &Ask, mut f: impl FnMut(u16, u8, u16)) {
    for &c in ask.state.pool.iter().filter(|&&c| mana::count(c) != 0) {
        f(mana::key_of(c), mask_of(c), mana::count(c));
    }
    for (i, p) in ask.play.plain.iter().enumerate() {
        let n = p.n.saturating_sub(at(&ask.state.spent, i));
        if n != 0 {
            f(p.key, p.mask, n.into());
        }
    }
}

/// Whether the pool, the plain sources and one use of each of the first `yields` yields have more
/// different mana than a pool holds: only then can a pool overflow, and a plan has to say whether it
/// does ([`Plan::fits`]).
fn crowded(ask: &Ask, yields: u8) -> bool {
    let own = |w: u32| (mana::key_of(w), mask_of(w));
    let pool = ask.state.pool.iter().filter(|&&c| mana::count(c) != 0);
    let plain = ask.play.plain.iter().map(|p| (p.key, p.mask));
    let add = ask.seat.add.iter().take(yields.into());
    let add = add.flat_map(|y| {
        let mask = if y.n == 0 { 0 } else { y.mask & !how::BITS };
        [own(y.words[0]), own(y.words[1]), (y.key, mask)]
    });
    let all = || {
        pool.clone()
            .map(|&c| own(c))
            .chain(plain.clone())
            .chain(add.clone())
    };
    let most: u32 = all().map(|(_, m)| m.count_ones().max(1)).sum();
    if most as usize <= mana::CELLS {
        return false;
    }
    let mut each = State::default();
    let word = |key: u16, t: usize| u32::from(key & !0x0f00 | (t as u16) << 8) | 1 << 16;
    pool.clone().any(|&c| !each.add(c))
        || all().any(|(key, m)| bits(m.into()).any(|t| !each.add(word(key, t))))
}

/// Whether a step that the records do not hold may still come.
fn open_ahead(ahead: &Ahead, end: &End, s: &State) -> bool {
    let seat = end.seat;
    let some = seat.tap_open | seat.go_open != 0;
    bits(ahead.rows).any(|i| {
        let r = at(&seat.row, i);
        let set = if some && r.n != 0 {
            at(&seat.pick, usize::from(r.pick).wrapping_sub(1))
        } else {
            0
        };
        seat.open(&r, set) && ahead.uses(end, &r, s) != 0
    })
}

/// A position: the state, its pool and plain mana counted by kind instead.
#[derive(Clone, Copy, Debug)]
struct Pos {
    s: State,
    units: [u16; KINDS],
    /// How many of the abilities under way ([`Next::begun`]) are still to be paid for.
    owe: u8,
    /// The objects that left before anything that can still be paid for was begun ([`next`]).
    left: Set,
}

impl Pos {
    fn hash(&self) -> u64 {
        let s = &self.s;
        let two = |a: u32, b: u32| u64::from(a) << 32 | u64::from(b);
        let mut h = 0u64;
        let mut mix = |w: u64| h = (h.rotate_left(23) ^ w).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        mix(two(s.tapped, s.field));
        mix(two(s.hand, s.yard));
        mix(two(
            s.life as u32,
            u32::from(self.owe) << 16 | u32::from(s.energy),
        ));
        mix(two(self.left, s.again));
        for c in s.left.chunks(8) {
            mix(c.iter().fold(0, |w, &b| w << 8 | u64::from(b)));
        }
        for c in self.units.chunks(4) {
            mix(c.iter().fold(0, |w, &n| w << 16 | u64::from(n)));
        }
        h ^= h >> 29;
        h.wrapping_mul(0xbf58_476d_1ce4_e5b9).max(1)
    }
}

/// The step being taken.
#[derive(Clone, Copy, Debug)]
struct Turn {
    row: u8,
    fee: u8,
    add: u8,
    /// Not in the records.
    open: bool,
    /// Nor do they say that it can be made ([`May::Unsure`]).
    unsure: bool,
    /// Its place in the path.
    depth: u8,
    picks: Set,
    /// The mana before it, where it changes nothing else but life ([`Search::idle`]).
    before: Option<[u16; KINDS]>,
}

/// A search on its way.
struct Search<'a, 'r> {
    ask: &'a Ask<'a>,
    /// What the way has to hold.
    next: Next<'a>,
    /// What plain sources add, while the cost of the first step is paid.
    held: [u16; KINDS],
    /// What the rules code makes of open steps, if it is asked to.
    run: Option<&'a mut Run<'r>>,
    /// Whether the end was found on a board after one of them.
    beyond: bool,
    /// Where the plan goes, if one is wanted.
    out: Option<&'a mut Plan>,
    seat: &'a Seat,
    end: End<'a>,
    ahead: Ahead,
    bills: Bills,
    kinds: Kinds,
    gains: [Gain; super::table::YIELDS],
    like: Like,
    /// Whether a step out of the records may come at all.
    open: bool,
    /// The rows of which every use is one, a bit each.
    open_rows: u64,
    /// Those of them that do not say their mana either ([`flag::OPEN`]).
    blank_rows: u64,
    /// Which table of the question this is ([`Run::tables`]).
    table: u64,
    seen: &'a mut [u64],
    positions: u32,
    ways: u32,
    why: Option<Why>,
    halt: bool,
    path: plan::Path,
    /// Where it began, if the pool may have no room for some mana.
    tight: Option<Pos>,
    /// Whether every step of the way stays in the plan: one that gives nothing can make room.
    whole: bool,
    /// Open steps are taken as if the records held them, to find the one to begin with ([`deep`]): so many
    /// more of them.
    guess: Option<u8>,
    /// The first of them on the way found so.
    begin: Option<deep::Begin>,
    /// That step, once the rules code has made it.
    tried: u64,
}

/// What the first `yields` of the table add, by kind; `None` where there is no room for the kinds.
fn gains(
    ask: &Ask,
    yields: u8,
    (bills, kinds): (&Bills, &mut Kinds),
) -> Option<[Gain; super::table::YIELDS]> {
    let mut gains = [Gain::NOTHING; super::table::YIELDS];
    // The first round finds the kinds, the second numbers them.
    for _ in 0..2 {
        for (g, y) in gains.iter_mut().zip(&ask.seat.add).take(yields.into()) {
            *g = Gain::new(y, bills, kinds)?;
        }
    }
    Some(gains)
}

/// Where a search starts, with `owe` abilities under way: the pool and the plain mana as units.
fn start(ask: &Ask, owe: u8, (bills, kinds): (&Bills, &Kinds)) -> Pos {
    let mut pos = Pos {
        s: *ask.state,
        units: [0; KINDS],
        owe,
        left: 0,
    };
    (pos.s.pool, pos.s.spent) = ([0; mana::CELLS], [0; PLAIN]);
    each_unit(ask, |key, mask, n| {
        let k = usize::from(kinds.of(bills.reach(key, mask)));
        if let Some(u) = pos.units.get_mut(k) {
            *u = u.saturating_add(n);
        }
    });
    pos
}

/// [`search`] where the plain mana does not settle it, or a plan is asked for.
#[cold]
#[inline(never)]
fn hard<'a>(
    ask: &'a Ask<'a>,
    next: Next<'a>,
    on: (End<'a>, Ahead),
    none: Answer,
    (seen, plan): (&'a mut [u64], Option<&'a mut Plan>),
    run: Option<&'a mut Run<'_>>,
) -> Told {
    let limit = |answer, positions| Told { answer, positions };
    let Some((mut search, pos)) = set_up(ask, next, on, (seen, plan), run) else {
        return limit(Answer::Limit(Why::Size), 0);
    };
    let answer = if search.begin() || !search.halt && search.go(&pos, 0) {
        let out = search.out.take().filter(|_| !search.beyond);
        if out.is_none_or(|p| search.plan(ask, &pos, p)) {
            Answer::Yes
        } else {
            Answer::Limit(Why::Uses)
        }
    } else {
        search.why.map_or(none, Answer::Limit)
    };
    if let Some(run) = search.run {
        (run.positions, run.ways) = (search.positions, search.ways);
    }
    limit(answer, search.positions)
}

/// Those of `rows` that pass `is`, a bit each.
fn rows_with(rows: u64, seat: &Seat, is: impl Fn(&Row) -> bool) -> u64 {
    let rows = bits(rows).filter(|&i| is(&at(&seat.row, i)));
    rows.fold(0, |s, i| s | 1 << i)
}

/// The search of `ask` and where it starts; `None` where it has more kinds of mana than there is room for.
fn set_up<'a, 'r>(
    ask: &'a Ask<'a>,
    next: Next<'a>,
    (end, mut ahead): (End<'a>, Ahead),
    (seen, plan): (&'a mut [u64], Option<&'a mut Plan>),
    run: Option<&'a mut Run<'r>>,
) -> Option<(Search<'a, 'r>, Pos)> {
    // What pays already needs no row.
    let yields = if seen.is_empty() { 0 } else { ask.seat.yields };
    let bills = Bills::new(ask.seat, ask.play);
    let mut kinds = Kinds::EMPTY;
    let mut fits = true;
    each_unit(ask, |key, mask, _| {
        fits &= kinds.add(bills.reach(key, mask))
    });
    let gains = gains(ask, yields, (&bills, &mut kinds));
    let gains = gains.filter(|_| fits)?;
    // No mana there is pays the fee of these rows.
    let dear = |&i: &usize| {
        let fee = usize::from(at(&ask.seat.row, i).fee);
        fee != 0 && !kinds.pay(&bills.get(fee), fee)
    };
    ahead.rows &= !bits(ahead.rows).filter(dear).fold(0, |s, i| s | 1 << i);
    let mut pos = start(ask, next.begun.len() as u8, (&bills, &kinds));
    let mut like = Like::new(
        (ask.seat, end.first, next.sources(ask.seat)),
        ask.play,
        ahead.rows,
        end.help,
    );
    let tight = crowded(ask, yields).then_some(pos);
    if tight.is_some() {
        // No step is for nothing where its mana may be too much.
        like.free = 0;
    }
    like.trim(&mut pos.s);
    let open_rows = rows_with(ahead.rows, ask.seat, |r| ask.seat.open(r, 0));
    let search = Search {
        ask,
        next,
        held: [0; KINDS],
        beyond: false,
        out: plan,
        seat: ask.seat,
        bills,
        kinds,
        gains,
        like,
        open: open_ahead(&ahead, &end, ask.state),
        open_rows,
        blank_rows: rows_with(open_rows, ask.seat, |r| r.has(flag::OPEN)),
        end,
        ahead,
        table: run.as_ref().map_or(0, |r| r.tables),
        seen,
        positions: run.as_ref().map_or(0, |r| r.positions),
        ways: run.as_ref().map_or(0, |r| r.ways),
        run,
        why: None,
        halt: false,
        path: plan::Path::EMPTY,
        tight,
        whole: false,
        guess: None,
        begin: None,
        tried: 0,
    };
    Some((search, pos))
}

impl Search<'_, '_> {
    /// Whether the play can be paid from `p`, `depth` steps on.
    fn go(&mut self, p: &Pos, depth: u8) -> bool {
        if depth == 0
            && let Some(First { rows, with, .. }) = self.next.first
        {
            return self.first(p, rows, with);
        }
        let (there, units) = self.there(p);
        if p.owe == 0 && self.end.paid(&p.s, there) {
            self.path.finish(p.s, p.units, depth);
            return self.tight.is_none_or(|start| self.holds(&start));
        }
        // Once a step out of the records was left out the answer is no longer no.
        let open = self.open
            && (self.why.is_none() || self.run.is_some())
            && open_ahead(&self.ahead, &self.end, &p.s);
        if !open && !self.ahead.hope(&self.end, &p.s, there, units) || !self.fresh(p.hash()) {
            return false;
        }
        if usize::from(depth) >= STEPS {
            self.why = self.why.or(Some(Why::Steps));
            return false;
        }
        for i in bits(self.like.free) {
            let r = at(&self.seat.row, i);
            if self.useful(&r) && self.may(&r, &p.s) == May::Yes {
                return self.take(p, i, 0, depth);
            }
        }
        // What the rules code makes comes first: it is best made while everything is still there. Most of
        // all a row that does not say its mana: where nothing pays without it, all others are made for
        // nothing.
        let rows = self.ahead.rows & !self.like.free;
        let (blank, first) = if self.run.is_some() {
            (self.blank_rows, self.open_rows & !self.blank_rows)
        } else {
            (0, 0)
        };
        let order = [blank, first, !(blank | first)];
        for i in order.into_iter().flat_map(|of| bits(rows & of)) {
            let r = at(&self.seat.row, i);
            if self.can_be_next(p, (i, depth), &r)
                && self.may(&r, &p.s) != May::No
                && !self.like.later(self.seat, &p.s, r.obj)
                && self.pick(p, i, (self.seat.can_pick(&r, &p.s), r.n), 0, depth)
            {
                return true;
            }
            if self.halt {
                return false;
            }
        }
        false
    }

    /// Whether `r`, `depth` steps on, was tried before all steps of the way, and need not be after one: only its own tap uses it, and
    /// all that it does besides its mana is to the life of others. What is used before it can be used after it, or
    /// [`Self::go_on`] has said that it can't.
    fn was_first(&self, r: &Row, depth: u8) -> bool {
        depth != 0
            && self.run.is_some()
            && self.guess.is_none()
            && self.next.none()
            && r.far()
            && r.only_taps()
    }

    /// Whether `r` can be used in `s`, but for its mana cost.
    fn may(&self, r: &Row, s: &State) -> May {
        self.seat.may(r, s, self.end.first)
    }

    /// Whether the pool has room for all mana on the way found from `start`.
    #[cold]
    #[inline(never)]
    fn holds(&mut self, start: &Pos) -> bool {
        let (path, mut plan) = (self.path, Plan::EMPTY);
        for whole in [false, true] {
            self.whole = whole;
            self.why = if !self.plan(self.ask, start, &mut plan) {
                Some(Why::Uses)
            } else if !plan.fits(self.ask) {
                Some(Why::Pool)
            } else {
                return true;
            };
            self.path = path;
        }
        self.whole = false;
        false
    }

    /// Notes a position; `false` for one seen before, or when there is no room for more.
    fn fresh(&mut self, h: u64) -> bool {
        let h = (h ^ self.table.wrapping_mul(0x9e37_79b9_7f4a_7c15)).max(1);
        let first = h as usize % SEEN;
        for i in (first..SEEN).chain(0..first) {
            match self.seen.get_mut(i) {
                Some(e) if *e == h => return false,
                Some(e) if *e == 0 && (self.positions as usize) < POSITIONS => {
                    *e = h;
                    self.positions += 1;
                    return true;
                }
                Some(e) if *e != 0 => {}
                _ => break,
            }
        }
        (self.why, self.halt) = (Some(Why::Positions), true);
        false
    }

    /// Whether a use of `r` can be good for anything: its mana, life, a card that it moves, or an object that it taps
    /// for a part which untaps it.
    fn useful(&self, r: &Row) -> bool {
        let picks = at(&self.seat.pick, usize::from(r.pick).wrapping_sub(1));
        r.has(flag::OPEN) && self.guess.is_none()
            || self.open && self.seat.open(r, Set::MAX)
            || self.gain_of(r.add).any_use()
            || self.like.life && r.takes() < 0
            || self.like.moves(self.seat, r.own(), bit(r.obj))
            || r.n != 0 && self.like.moves(self.seat, r.picked(), picks)
            || self.seat.heeds && self.open
            || self
                .ask
                .play
                .near
                .is_some_and(|n| n.tapped & r.taps(picks) != 0)
    }

    /// Tries row `i` with every choice of `n` more of `set`, `got` chosen. Of objects that are alike
    /// the first are chosen.
    fn pick(&mut self, p: &Pos, i: usize, (mut set, n): (Set, u8), got: Set, depth: u8) -> bool {
        if n == 0 {
            return self.take(p, i, got, depth);
        }
        let own = usize::from(at(&self.seat.row, i).obj);
        while set.count_ones() >= n.into() {
            let x = set.trailing_zeros() as usize;
            set &= set - 1;
            if self.pick(p, i, (set, n - 1), got | 1 << x, depth) {
                return true;
            }
            if self.halt {
                return false;
            }
            let like = |&y: &usize| y != own && x != own && self.like.same(self.seat, &p.s, x, y);
            set &= !bits(set.into()).filter(like).fold(0, |s, y| s | 1 << y);
        }
        false
    }

    /// Tries row `i` with `picks`.
    fn take(&mut self, p: &Pos, i: usize, picks: Set, depth: u8) -> bool {
        self.ways += 1;
        if self.ways > WAYS {
            (self.why, self.halt) = (Some(Why::Positions), true);
            return false;
        }
        let r = at(&self.seat.row, i);
        let mut turn = Turn {
            row: i as u8,
            fee: r.fee,
            add: r.add,
            open: self.seat.open(&r, picks),
            unsure: self.may(&r, &p.s) == May::Unsure,
            depth,
            picks,
            before: None,
        };
        let mut q = *p;
        self.seat.make(&r, picks, &mut q.s);
        self.follow(&mut q, i, depth);
        self.like.trim(&mut q.s);
        turn.before = self.idle(p, &q, &turn).then_some(p.units);
        self.pay(&mut q, &turn, (0, None), 0)
    }

    /// Whether the step `t` from `p` to `q`, but for its mana, only costs mana and maybe life: where it adds the
    /// mana that it cost, nothing is won, and one mana could be changed for its like once for each life there is.
    fn idle(&self, p: &Pos, q: &Pos, t: &Turn) -> bool {
        let first = t.depth == 0 && self.next.first.is_some();
        t.fee != 0
            && !t.open
            && !first
            && q.s.life <= p.s.life
            && (q.owe, q.left) == (p.owe, p.left)
            && State {
                life: p.s.life,
                again: p.s.again,
                ..q.s
            } == p.s
    }

    /// Pays the fee of `t` from group `g` on, `left` pips of it, with units of kind `from` or later,
    /// in every way; then goes on.
    fn pay(
        &mut self,
        q: &mut Pos,
        t: &Turn,
        (mut g, left): (usize, Option<u16>),
        from: u32,
    ) -> bool {
        let bill = self.bills.get(t.fee.into());
        if t.fee == 0 {
            return self.gain(q, t);
        }
        let (mut need, mut from) = (left.unwrap_or_else(|| bill.want(0)), from);
        while need == 0 {
            (g, from) = (g + 1, 0);
            if g == GROUPS {
                return self.gain(q, t);
            }
            need = bill.want(g);
        }
        let all = self.kinds.least(&q.units, group(t.fee.into(), g));
        let ways = all >> from << from;
        for k in bits(ways) {
            let there = at(&q.units, k);
            // With one way only there is nothing to weigh.
            let n = if ways.count_ones() == 1 {
                need.min(there)
            } else {
                1
            };
            if let Some(u) = q.units.get_mut(k) {
                *u = there - n;
            }
            let m = self.path.m;
            self.path.paid(t.depth, g, k, n);
            if self.pay(q, t, (g, Some(need - n)), k as u32) {
                return true;
            }
            self.path.m = m;
            if let Some(u) = q.units.get_mut(k) {
                *u = there;
            }
            if self.halt {
                return false;
            }
        }
        false
    }

    /// Adds the mana of `t`, its types chosen in every way that matters, and goes on.
    fn gain(&mut self, q: &mut Pos, t: &Turn) -> bool {
        if t.depth == 0 && self.next.first.is_some() {
            // Its cost is paid, so that plain sources count again.
            let mut all = *q;
            for (u, held) in all.units.iter_mut().zip(self.held) {
                *u += held;
            }
            return self.gained(&mut all, t);
        }
        self.gained(q, t)
    }

    /// [`Self::gain`] with all the mana there is.
    fn gained(&mut self, q: &mut Pos, t: &Turn) -> bool {
        if t.unsure {
            self.why = self.why.or(Some(Why::Open));
            return false;
        }
        let gain = self.gain_of(t.add);
        let types = match gain.how {
            how::EACH => 0,
            how::SAME => 1,
            _ => u32::from(gain.n).min(gain.mask.count_ones()),
        };
        let before = q.units;
        for set in 0..=if types == 0 { 0 } else { gain.mask } {
            if set & !gain.mask != 0 || set.count_ones() != types || self.worse(&gain, set) {
                continue;
            }
            self.path.step(t.depth, t.row, t.picks, set);
            let m = self.path.m;
            let paid = match self.guess {
                None if t.open => self.make(q, t, set),
                // No table is left for it.
                Some(0) if t.open => {
                    self.why = self.why.or(Some(Why::Open));
                    false
                }
                guess => {
                    self.guess = guess.map(|n| n - u8::from(t.open));
                    gain.add(&mut q.units, set);
                    let paid = t.before != Some(q.units) && self.go(q, t.depth + 1);
                    self.guess = guess;
                    paid
                }
            };
            if paid {
                q.units = before;
                self.begins(q, t, (m, set));
                return true;
            }
            q.units = before;
            if self.halt {
                break;
            }
        }
        false
    }

    /// What a row with the yield `add` ([`Row::add`]) gives.
    fn gain_of(&self, add: u8) -> Gain {
        let i = usize::from(add).wrapping_sub(1);
        self.gains.get(i).copied().unwrap_or(Gain::NOTHING)
    }

    /// The mana of `p` as the total sees it, and how many units it is.
    fn there(&self, p: &Pos) -> (There, u32) {
        let (mut there, mut units) = (There::EMPTY, 0);
        for (k, &n) in p.units.iter().enumerate().filter(|k| *k.1 != 0) {
            there.add(serves((self.kinds.reach(k as u8) & TOTAL) as u16), n);
            units += u32::from(n);
        }
        (there, units)
    }

    /// Whether another type in place of one of `set` is as good and more, or as good and earlier.
    fn worse(&self, gain: &Gain, set: u8) -> bool {
        let reach = |t: usize| match at(&gain.each, t) {
            NONE => 0,
            k => self.kinds.reach(k),
        };
        let out = gain.mask & !set;
        bits(set.into()).any(|t| {
            let better = |o: usize| reach(t) & !reach(o) == 0 && (reach(t) != reach(o) || o < t);
            bits(out.into()).any(better)
        })
    }
}

const _: () = assert!(ROWS <= u64::BITS as usize && OBJS <= u8::MAX as usize && POSITIONS < SEEN);
