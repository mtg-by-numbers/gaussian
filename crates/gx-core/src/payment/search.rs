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
//! **Limit is not no.** Where the search stops early, or a step is not in the records, the answer is
//! [`Answer::Limit`] with the reason.
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md), "Packed rows".

use gx_state::event::mana;

use super::step::bit;
use super::table::{OBJS, OWN, PLAIN, Play, ROWS, Row, Seat, Set, State, flag, how};

mod end;
mod fit;
mod like;
mod plan;
mod unit;

pub use plan::{Move, Plan, STEPS, USES, Use};

use end::End;
use fit::There;
use like::Like;
use unit::{Bills, GROUPS, Gain, KINDS, Kinds, NONE, TOTAL, at, bits, group, mask_of};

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
    /// A step is not in the records.
    Open,
    /// [`POSITIONS`], or too many ways between them.
    Positions,
    /// [`STEPS`].
    Steps,
    /// The plan has more than [`USES`] different uses of mana.
    Uses,
}

/// What the search says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// It can be paid.
    Yes,
    /// It can't, whatever is done.
    No,
    /// Not known: the play is offered, and automatic payment stops and asks.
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
pub fn search(ask: &Ask, plan: Option<&mut Plan>) -> Told {
    let told = |answer| Told {
        answer,
        positions: 0,
    };
    if ask.play.own.len() > OWN || ask.play.plain.len() > PLAIN {
        return told(Answer::Limit(Why::Size));
    }
    let (rows, help, odd) = split(ask);
    let end = End::new(ask.seat, ask.play, rows, help);
    let (there, units) = plain(ask);
    let paid = end.paid(ask.state, there);
    if paid && plan.is_none() {
        return told(Answer::Yes);
    }
    let none = if ask.seat.full != 0 {
        Answer::Limit(Why::Table)
    } else if odd {
        Answer::Limit(Why::Size)
    } else {
        Answer::No
    };
    if !paid {
        let ahead = rows != 0 && open_ahead(ask.seat, &end, ask.state);
        if rows == 0 || !ahead && !end.hope(ask.state, there, units) {
            return told(none);
        }
    }
    hard(ask, end, none, plan)
}

/// The rows that may be used, those that help at the end, and whether one was left out.
fn split(ask: &Ask) -> (u64, u64, bool) {
    let (mut rows, mut help, mut odd) = (0, 0, false);
    for (i, r) in ask.seat.rows().iter().enumerate() {
        let helps = |y: &super::table::Yield| y.mask & how::BITS == how::HELP;
        if ask.seat.adds(r).is_some_and(helps) {
            let one = ask.seat.adds(r).is_some_and(|y| y.n == 1);
            if one && r.only_taps() && r.life == 0 {
                help |= 1 << i;
            } else {
                odd = true;
            }
        } else if !ask.taps_only || r.only_taps() {
            rows |= 1 << i;
        }
    }
    (rows, help, odd)
}

/// The mana of the pool and the plain sources as the total sees it, and how many units it is.
fn plain(ask: &Ask) -> (There, u32) {
    let bill = unit::Bill {
        pips: ask.play.total,
        either: 0,
        admit: ask.play.admit,
    };
    let (mut there, mut units) = (There::EMPTY, 0);
    each_unit(ask, |key, mask, n| {
        there.add(bill.reach(key, mask) as u16, n);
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

/// Whether a step that the records do not hold may still come.
fn open_ahead(seat: &Seat, end: &End, s: &State) -> bool {
    let some = seat.tap_open | seat.go_open != 0;
    bits(end.rows).any(|i| {
        let r = at(&seat.row, i);
        let set = if some && r.n != 0 {
            at(&seat.pick, usize::from(r.pick).wrapping_sub(1))
        } else {
            0
        };
        seat.open(&r, set) && end.uses(&r, s) != 0
    })
}

/// A position: the state, its pool and plain mana counted by kind instead.
#[derive(Clone, Copy, Debug)]
struct Pos {
    s: State,
    units: [u16; KINDS],
}

impl Pos {
    fn hash(&self) -> u64 {
        let s = &self.s;
        let two = |a: u32, b: u32| u64::from(a) << 32 | u64::from(b);
        let mut h = 0u64;
        let mut mix = |w: u64| h = (h.rotate_left(23) ^ w).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        mix(two(s.tapped, s.field));
        mix(two(s.hand, s.yard));
        mix(two(s.life as u32, s.energy.into()));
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
    /// Its place in the path.
    depth: u8,
    picks: Set,
}

/// A search on its way.
struct Search<'a> {
    seat: &'a Seat,
    end: End<'a>,
    bills: Bills,
    kinds: Kinds,
    gains: [Gain; super::table::YIELDS],
    like: Like,
    /// Whether a step out of the records may come at all.
    open: bool,
    seen: [u64; SEEN],
    positions: u32,
    ways: u32,
    why: Option<Why>,
    halt: bool,
    path: plan::Path,
}

/// [`search`] where the plain mana does not settle it, or a plan is asked for.
#[cold]
#[inline(never)]
fn hard(ask: &Ask, end: End, none: Answer, plan: Option<&mut Plan>) -> Told {
    let bills = Bills::new(ask.seat, ask.play);
    let limit = |answer, positions| Told { answer, positions };
    let mut kinds = Kinds::EMPTY;
    let mut fits = true;
    each_unit(ask, |key, mask, _| {
        fits &= kinds.add(bills.reach(key, mask))
    });
    let mut gains = [Gain::NOTHING; super::table::YIELDS];
    // The first round finds the kinds, the second numbers them.
    for _ in 0..2 {
        for (g, y) in gains
            .iter_mut()
            .zip(&ask.seat.add)
            .take(ask.seat.yields.into())
        {
            match Gain::new(y, &bills, &mut kinds) {
                Some(new) => *g = new,
                None => fits = false,
            }
        }
    }
    if !fits {
        return limit(Answer::Limit(Why::Size), 0);
    }
    let mut pos = Pos {
        s: *ask.state,
        units: [0; KINDS],
    };
    (pos.s.pool, pos.s.spent) = ([0; mana::CELLS], [0; PLAIN]);
    each_unit(ask, |key, mask, n| {
        let k = usize::from(kinds.of(bills.reach(key, mask)));
        if let Some(u) = pos.units.get_mut(k) {
            *u = u.saturating_add(n);
        }
    });
    let like = Like::new(ask.seat, ask.play, end.rows, end.help);
    like.trim(&mut pos.s);
    let mut search = Search {
        seat: ask.seat,
        bills,
        kinds,
        gains,
        like,
        open: open_ahead(ask.seat, &end, ask.state),
        end,
        seen: [0; SEEN],
        positions: 0,
        ways: 0,
        why: None,
        halt: false,
        path: plan::Path::EMPTY,
    };
    let answer = if search.go(&pos, 0) {
        if plan.is_none_or(|p| search.plan(ask, p)) {
            Answer::Yes
        } else {
            Answer::Limit(Why::Uses)
        }
    } else {
        search.why.map_or(none, Answer::Limit)
    };
    limit(answer, search.positions)
}

impl Search<'_> {
    /// Whether the play can be paid from `p`, `depth` steps on.
    fn go(&mut self, p: &Pos, depth: u8) -> bool {
        let (mut there, mut units) = (There::EMPTY, 0u32);
        for (k, &n) in p.units.iter().enumerate().filter(|k| *k.1 != 0) {
            there.add((self.kinds.reach(k as u8) & TOTAL) as u16, n);
            units += u32::from(n);
        }
        if self.end.paid(&p.s, there) {
            self.path.finish(p.s, p.units, depth);
            return true;
        }
        // Once a step out of the records was met the answer is no longer no.
        let ahead = self.open && self.why.is_none() && open_ahead(self.seat, &self.end, &p.s);
        if !ahead && !self.end.hope(&p.s, there, units) || !self.fresh(p.hash()) {
            return false;
        }
        if usize::from(depth) >= STEPS {
            self.why = self.why.or(Some(Why::Steps));
            return false;
        }
        for i in bits(self.like.free) {
            let r = at(&self.seat.row, i);
            if self.useful(&r) && self.seat.can(&r, &p.s) {
                return self.take(p, i, 0, depth);
            }
        }
        for i in bits(self.end.rows & !self.like.free) {
            let r = at(&self.seat.row, i);
            if self.useful(&r)
                && self.seat.can(&r, &p.s)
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

    /// Notes a position; `false` for one seen before, or when there is no room for more.
    fn fresh(&mut self, h: u64) -> bool {
        let mut i = h as usize % SEEN;
        loop {
            match self.seen.get_mut(i) {
                Some(e) if *e == h => return false,
                Some(e) if *e == 0 => {
                    if self.positions as usize == POSITIONS {
                        (self.why, self.halt) = (self.why.or(Some(Why::Positions)), true);
                        return false;
                    }
                    *e = h;
                    self.positions += 1;
                    return true;
                }
                _ => i = (i + 1) % SEEN,
            }
        }
    }

    /// Whether a use of `r` can be good for anything: its mana, or a card that it moves.
    fn useful(&self, r: &Row) -> bool {
        let gain = usize::from(r.add).checked_sub(1);
        let picks = at(&self.seat.pick, usize::from(r.pick).wrapping_sub(1));
        r.has(flag::OPEN)
            || self.open && self.seat.open(r, Set::MAX)
            || gain.is_some_and(|i| self.gains.get(i).is_some_and(Gain::any_use))
            || self.like.moves(self.seat, r.own(), bit(r.obj))
            || r.n != 0 && self.like.moves(self.seat, r.picked(), picks)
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
            (self.why, self.halt) = (self.why.or(Some(Why::Positions)), true);
            return false;
        }
        let r = at(&self.seat.row, i);
        let turn = Turn {
            row: i as u8,
            fee: r.fee,
            add: r.add,
            open: self.seat.open(&r, picks),
            depth,
            picks,
        };
        let mut q = *p;
        self.seat.make(&r, picks, &mut q.s);
        self.like.trim(&mut q.s);
        self.pay(&mut q, &turn, (0, None), 0)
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
            if self.pay(q, t, (g, Some(need - n)), k as u32) {
                return self.path.paid(t.depth, g, k, n);
            }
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
        if t.open {
            self.why = self.why.or(Some(Why::Open));
            return false;
        }
        let gain = usize::from(t.add).checked_sub(1);
        let gain = gain.map_or(Gain::NOTHING, |i| {
            self.gains.get(i).copied().unwrap_or(Gain::NOTHING)
        });
        let before = q.units;
        let add = |units: &mut [u16; KINDS], k: u8, n: u8| {
            if let Some(u) = units.get_mut(usize::from(k)) {
                *u = u.saturating_add(n.into());
            }
        };
        for (k, n) in gain.words {
            add(&mut q.units, k, n);
        }
        if gain.how == how::EACH {
            add(&mut q.units, gain.any, gain.n);
            if self.go(q, t.depth + 1) {
                return self.path.step(t.depth, t.row, t.picks, 0);
            }
            q.units = before;
            return false;
        }
        let fixed = q.units;
        let types = if gain.how == how::SAME {
            1
        } else {
            u32::from(gain.n).min(gain.mask.count_ones())
        };
        let each = if gain.how == how::SAME { gain.n } else { 1 };
        for set in 1..=gain.mask {
            if set & !gain.mask != 0 || set.count_ones() != types || self.worse(&gain, set) {
                continue;
            }
            for ty in bits(set.into()) {
                add(&mut q.units, at(&gain.each, ty), each);
            }
            if self.go(q, t.depth + 1) {
                return self.path.step(t.depth, t.row, t.picks, set);
            }
            q.units = fixed;
            if self.halt {
                break;
            }
        }
        q.units = before;
        false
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
