//! `gx-core::payment::search::plan`: how a payment is made, from what the search found.
//!
//! The search counts mana by kind. A plan names it: which plain source pays which pip as what type,
//! and which type a unit gets that was left open until it was used.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Packed rows".

use gx_prog::spell::GENERIC;
use gx_state::event::mana;

use super::fit::{HELPED, There, serves};
use super::unit::{Bill, KINDS, TOTAL, at, bits, group, mask_of};
use super::{Ask, Pos, Search};
use crate::payment::step::May;
use crate::payment::table::{OWN, PLAIN, Set, State, Yield, how};

/// Steps of a plan.
pub const STEPS: usize = 32;
/// Different uses of mana of a plan.
pub const USES: usize = 64;

/// One step of a plan: a row, used once.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Move {
    /// The row's place.
    pub row: u8,
    /// What its cost picks.
    pub picks: Set,
    /// How many of the units whose type is chosen have each type. Where these are fewer than the
    /// yield has, any type does for the rest.
    pub types: [u8; mana::TYPES],
}

/// Units of mana that pay for something.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Use {
    /// The step whose fee they pay; [`Plan::n`] for the total at the end.
    pub at: u8,
    /// 0: they are in the pool then. Otherwise the place in `Play::plain`, counted from 1, of the
    /// sources to tap for them at that point.
    pub from: u8,
    /// The units, as a mana word.
    pub word: u32,
}

/// How to pay: the steps in order, then everything of the play itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plan {
    /// The steps; the first [`Self::n`] count.
    pub steps: [Move; STEPS],
    /// How many steps.
    pub n: u8,
    /// What mana pays what, in the order of the steps; the first [`Self::m`] count.
    pub uses: [Use; USES],
    /// How many uses.
    pub m: u8,
    /// The helpers' rows used at the end, a bit each.
    pub help: u64,
    /// What each part of the play's own cost takes.
    pub own: [Set; OWN],
    /// What is tapped for its part by power ([`super::super::table::Play::power`]).
    pub power: Set,
    /// The cards of the graveyard that pay generic pips.
    pub delve: Set,
}

impl Use {
    /// [`Self::at`] of units that pay for nothing yet: their sources are tapped just before the last
    /// step, which could take them away, and the units stay in the pool ([`super::search_real`]).
    pub const FLOAT: u8 = u8::MAX;
}

impl Plan {
    /// No plan.
    pub const EMPTY: Self = Self {
        steps: [Move {
            row: 0,
            picks: 0,
            types: [0; mana::TYPES],
        }; STEPS],
        n: 0,
        uses: [Use {
            at: 0,
            from: 0,
            word: 0,
        }; USES],
        m: 0,
        help: 0,
        own: [0; OWN],
        power: 0,
        delve: 0,
    };

    /// Its steps.
    pub fn steps(&self) -> &[Move] {
        self.steps.get(..usize::from(self.n)).unwrap_or(&[])
    }

    /// What mana pays what.
    pub fn uses(&self) -> &[Use] {
        self.uses.get(..usize::from(self.m)).unwrap_or(&[])
    }

    /// Whether the pool holds all mana that is there at once when `ask` is paid so.
    pub(super) fn fits(&self, ask: &Ask) -> bool {
        let mut s = State {
            pool: ask.state.pool,
            ..State::default()
        };
        for i in 0..=self.n {
            let uses = || self.uses().iter().filter(|u| u.at == i);
            if uses().any(|u| u.from != 0 && !s.add(u.word)) {
                return false;
            }
            for u in uses() {
                let mine = |c: &&mut u32| {
                    mana::count(**c) != 0 && mana::key_of(**c) == mana::key_of(u.word)
                };
                if let Some(c) = s.pool.iter_mut().find(mine) {
                    let left = mana::count(*c).saturating_sub(mana::count(u.word));
                    *c = if left == 0 {
                        0
                    } else {
                        u32::from(mana::key_of(u.word)) | u32::from(left) << 16
                    };
                }
            }
            let Some(m) = self.steps().get(usize::from(i)) else {
                return true;
            };
            let row = at(&ask.seat.row, m.row.into());
            let Some(y) = ask.seat.adds(&row) else {
                continue;
            };
            let any = y.n.saturating_sub(m.types.iter().sum());
            let low = (y.mask & !how::BITS).trailing_zeros() as usize;
            let types = m.types.iter().enumerate();
            let mut units = types.chain((any != 0).then_some((low, &any)));
            if !y.words.iter().all(|&w| s.add(w))
                || !units.all(|(t, &n)| s.add(mana::word(typed(y.key, t), n)))
            {
                return false;
            }
        }
        true
    }

    /// This way to an open step with all plain mana that it leaves made before it, the same way if there
    /// is none; `None` when there is no room for it.
    pub(super) fn floats(&self, ask: &Ask) -> Option<Self> {
        let mut out = *self;
        for (i, p) in ask.play.plain.iter().enumerate() {
            let used = self.uses().iter().filter(|u| usize::from(u.from) == i + 1);
            let used: u16 = used.map(|u| mana::count(u.word)).sum();
            let left = u16::from(p.n.saturating_sub(at(&ask.state.spent, i))).saturating_sub(used);
            let key = typed(p.key, p.mask.trailing_zeros() as usize);
            if !out.pays(Use::FLOAT, i as u8 + 1, key, left) {
                return None;
            }
        }
        Some(out)
    }

    /// Adds `n` units; `false` when there is no room.
    fn pays(&mut self, at: u8, from: u8, key: u16, mut n: u16) -> bool {
        while n != 0 {
            let part = n.min(255) as u8;
            let Some(u) = self.uses.get_mut(usize::from(self.m)) else {
                return false;
            };
            *u = Use {
                at,
                from,
                word: mana::word(key, part),
            };
            self.m += 1;
            n -= u16::from(part);
        }
        true
    }
}

/// Mana of one kind that pays pips of one group of a step's fee.
#[derive(Clone, Copy, Debug, Default)]
struct Paid {
    depth: u8,
    group: u8,
    kind: u8,
    n: u16,
}

/// The way to the position that is searched. A step and what pays its fee are written before the
/// search goes on from there, so the way stands when it ends paid.
#[derive(Clone, Copy, Debug)]
pub(super) struct Path {
    pub last: State,
    units: [u16; KINDS],
    n: u8,
    /// Row, picks, and the types chosen (a bit each).
    step: [(u8, Set, u8); STEPS],
    paid: [Paid; USES],
    /// More than `paid` holds: it did not fit.
    pub m: usize,
}

impl Path {
    pub const EMPTY: Self = Self {
        last: State {
            tapped: 0,
            field: 0,
            hand: 0,
            yard: 0,
            life: 0,
            pool: [0; mana::CELLS],
            spent: [0; PLAIN],
            left: [0; crate::payment::table::CELLS],
            energy: 0,
        },
        units: [0; KINDS],
        n: 0,
        step: [(0, 0, 0); STEPS],
        paid: [Paid {
            depth: 0,
            group: 0,
            kind: 0,
            n: 0,
        }; USES],
        m: 0,
    };

    /// The position it ends at, `depth` steps on.
    pub fn finish(&mut self, last: State, units: [u16; KINDS], depth: u8) {
        (self.last, self.units, self.n) = (last, units, depth);
    }

    /// Step `depth`.
    pub fn step(&mut self, depth: u8, row: u8, picks: Set, types: u8) {
        if let Some(s) = self.step.get_mut(usize::from(depth)) {
            *s = (row, picks, types);
        }
    }

    /// It without step `k`.
    fn without(&self, k: u8) -> Self {
        let mut out = *self;
        out.n -= 1;
        if let Some(rest) = out.step.get_mut(usize::from(k)..) {
            rest.rotate_left(1);
        }
        out.m = 0;
        for p in self.paid.iter().take(self.m).filter(|p| p.depth != k) {
            let depth = p.depth - u8::from(p.depth > k);
            out.paid(depth, p.group.into(), p.kind.into(), p.n);
        }
        out
    }

    /// `n` units of `kind` pay pips of `group` of the fee of step `depth`.
    pub fn paid(&mut self, depth: u8, group: usize, kind: usize, n: u16) {
        if let Some(p) = self.paid.get_mut(self.m) {
            *p = Paid {
                depth,
                group: group as u8,
                kind: kind as u8,
                n,
            };
        }
        self.m += 1;
    }
}

/// What is left of the mana of one step.
#[derive(Clone, Copy, Debug, Default)]
struct Got {
    words: [u8; 2],
    /// The units of each chosen type.
    each: [u8; mana::TYPES],
    /// Those with their type left open.
    any: u8,
}

/// The mana that is there at some point of a plan.
pub(super) struct Left {
    pool: [u16; mana::CELLS],
    plain: [u8; PLAIN],
    got: [Got; STEPS],
}

impl Search<'_, '_> {
    /// Writes the plan of the way found from `start`; `false` when it does not fit.
    pub(super) fn plan(&mut self, ask: &Ask, start: &Pos, out: &mut Plan) -> bool {
        if self.path.m > USES {
            return false;
        }
        // The search uses some rows before it knows whether it needs them. A step that the way has to
        // hold stays, needed or not: its mana takes room in the pool.
        let held = !self.next.none();
        let mut k = if self.whole || held { 0 } else { self.path.n };
        while let Some(i) = k.checked_sub(1) {
            k = match self.walk(start, &self.path.without(i)) {
                Some(less) => {
                    self.path = less;
                    less.n
                }
                None => i,
            };
        }
        let Some(mut left) = self.steps(ask, out) else {
            return false;
        };
        let path = &self.path;
        let mut fits = true;
        // What the search counted at the end, each thing by itself.
        let (end, s) = (&self.end, &path.last);
        let mut there = There::EMPTY;
        for k in 0..KINDS {
            let wants = serves((self.kinds.reach(k as u8) & TOTAL) as u16);
            there.push(wants, at(&path.units, k));
        }
        out.power = end.strong(s, there).unwrap_or(0);
        let power = out.power;
        let tappers = || end.tappers(s).filter(|t| power >> t.0 & 1 == 0);
        there.push(serves(1 << GENERIC), end.delve(s));
        for (_, wants) in tappers() {
            there.push(wants, 1);
        }
        let mut cards = 0;
        there.share(end.want, |i, g, n| {
            if i < KINDS {
                let paid = Paid {
                    depth: path.n,
                    group: if g == HELPED { GENERIC } else { g } as u8,
                    kind: i as u8,
                    n,
                };
                fits &= self.draw(ask, out, &mut left, (&self.bills.get(0), paid));
            } else if let Some(i) = i.checked_sub(KINDS + 1) {
                let x = tappers().nth(i).map_or(0, |t| t.0);
                match g.checked_sub(8).and_then(|p| out.own.get_mut(p)) {
                    Some(o) => *o |= 1 << x,
                    None => out.help |= self.helper(s, x, g),
                }
            } else {
                cards += n;
            }
        });
        let gone = end.leave(s).pick(ask.play.delve);
        for (o, p) in out.own.iter_mut().zip(gone) {
            *o |= p;
        }
        let taken = gone.iter().fold(0, |a, p| a | p);
        let free = ask.play.delve & s.yard & !taken;
        out.delve = bits(free.into())
            .take(cards.into())
            .fold(0, |d, x| d | 1 << x);
        fits
    }

    /// Writes the steps of the way and what pays their fees; then the mana that is left, or `None`
    /// when it does not fit.
    pub(super) fn steps(&self, ask: &Ask, out: &mut Plan) -> Option<Left> {
        let path = &self.path;
        *out = Plan::EMPTY;
        out.n = path.n;
        let mut left = self.left(ask, out);
        for p in path.paid.get(..path.m)? {
            let row = at(&self.seat.row, at(&path.step, p.depth.into()).0.into());
            let bill = self.bills.get(row.fee.into());
            if !self.draw(ask, out, &mut left, (&bill, *p)) {
                return None;
            }
        }
        Some(left)
    }

    /// `path` from `start`, if every step can be taken and the end is paid. A unit that is not there
    /// is replaced by the first other one that pays the same pip.
    fn walk(&self, start: &Pos, path: &Path) -> Option<Path> {
        let (mut p, mut out) = (*start, *path);
        out.m = 0;
        for (d, &(row, picks, set)) in path.step.iter().enumerate().take(path.n.into()) {
            let r = at(&self.seat.row, row.into());
            if self.may(&r, &p.s) != May::Yes || picks & !self.seat.can_pick(&r, &p.s) != 0 {
                return None;
            }
            let fee = path.paid.iter().take(path.m);
            for f in fee.filter(|f| usize::from(f.depth) == d) {
                let (mut need, mut kind) = (f.n, usize::from(f.kind));
                while need != 0 {
                    let u = p.units.get_mut(kind)?;
                    let n = need.min(*u);
                    (need, *u) = (need - n, *u - n);
                    if n != 0 {
                        out.paid(f.depth, f.group.into(), kind, n);
                    }
                    if need != 0 {
                        let pip = group(r.fee.into(), f.group.into());
                        kind = bits(self.kinds.least(&p.units, pip)).next()?;
                    }
                }
            }
            self.seat.make(&r, picks, &mut p.s);
            self.like.trim(&mut p.s);
            self.gain_of(r.add).add(&mut p.units, set);
        }
        out.finish(p.s, p.units, path.n);
        (out.m <= USES && self.end.paid(&p.s, self.there(&p).0)).then_some(out)
    }

    /// The row with which object `x` helps to pay a pip of group `g` in `s`, as a bit.
    fn helper(&self, s: &State, x: usize, g: usize) -> u64 {
        let fits = |&i: &usize| {
            let r = at(&self.seat.row, i);
            usize::from(r.obj) == x && self.seat.can(&r, s) && self.end.helps(&r) >> g & 1 != 0
        };
        bits(self.end.help).find(fits).map_or(0, |i| 1 << i)
    }

    /// The steps of the plan, and all the mana that comes to be there.
    fn left(&self, ask: &Ask, out: &mut Plan) -> Left {
        let mut left = Left {
            pool: ask.state.pool.map(mana::count),
            plain: [0; PLAIN],
            got: [Got::default(); STEPS],
        };
        for (i, (l, p)) in left.plain.iter_mut().zip(ask.play.plain).enumerate() {
            *l = p.n.saturating_sub(at(&ask.state.spent, i));
        }
        let steps = self.path.step.iter().take(out.n.into());
        for ((m, got), &(row, picks, set)) in out.steps.iter_mut().zip(&mut left.got).zip(steps) {
            (m.row, m.picks) = (row, picks);
            let Some(y) = self.seat.adds(&at(&self.seat.row, row.into())) else {
                continue;
            };
            got.words = y.words.map(|w| mana::count(w).min(255) as u8);
            let set = all_types(y, set);
            if set == 0 {
                got.any = y.n;
                continue;
            }
            let each = if set.count_ones() == 1 && y.mask & how::BITS == how::SAME {
                y.n
            } else {
                1
            };
            for t in bits(set.into()) {
                if let (Some(a), Some(b)) = (m.types.get_mut(t), got.each.get_mut(t)) {
                    (*a, *b) = (each, each);
                }
            }
        }
        left
    }

    /// Names the units of `paid`, which pay pips of `bill`: from the pool before a plain source.
    fn draw(
        &self,
        ask: &Ask,
        out: &mut Plan,
        left: &mut Left,
        (bill, paid): (&Bill, Paid),
    ) -> bool {
        let mine = |key, mask| self.kinds.of(self.bills.reach(key, mask)) == paid.kind;
        // The type a unit pays as.
        let ty = |key, mask| bill.types(paid.group.into(), key, mask).trailing_zeros() as usize;
        let mut draw = Draw { paid, fits: true };
        for (l, &c) in left.pool.iter_mut().zip(&ask.state.pool) {
            if mine(mana::key_of(c), mask_of(c)) {
                *l -= draw.give(out, *l, 0, mana::key_of(c));
            }
        }
        for (j, got) in left.got.iter_mut().enumerate().take(paid.depth.into()) {
            self.draw_step(out, j, got, (bill, &mut draw));
        }
        for (i, (l, p)) in left.plain.iter_mut().zip(ask.play.plain).enumerate() {
            if mine(p.key, p.mask) {
                let key = typed(p.key, ty(p.key, p.mask));
                *l -= draw.give(out, (*l).into(), i as u8 + 1, key) as u8;
            }
        }
        draw.fits && draw.paid.n == 0
    }

    /// Names units that step `j` added.
    fn draw_step(&self, out: &mut Plan, j: usize, got: &mut Got, (bill, draw): (&Bill, &mut Draw)) {
        let kind = draw.paid.kind;
        let mine = |key, mask| self.kinds.of(self.bills.reach(key, mask)) == kind;
        let row = at(&out.steps, j).row;
        let Some(y) = self.seat.adds(&at(&self.seat.row, row.into())) else {
            return;
        };
        for (l, &w) in got.words.iter_mut().zip(&y.words) {
            if mine(mana::key_of(w), mask_of(w)) {
                *l -= draw.give(out, (*l).into(), 0, mana::key_of(w)) as u8;
            }
        }
        for (t, l) in got.each.iter_mut().enumerate() {
            if *l != 0 && mine(y.key, 1 << t) {
                *l -= draw.give(out, (*l).into(), 0, typed(y.key, t)) as u8;
            }
        }
        let mask = y.mask & !how::BITS;
        if got.any != 0 && mine(y.key, mask) {
            let t = bill
                .types(draw.paid.group.into(), y.key, mask)
                .trailing_zeros() as usize;
            let n = draw.give(out, got.any.into(), 0, typed(y.key, t)) as u8;
            got.any -= n;
            if let Some(m) = out.steps.get_mut(j).and_then(|m| m.types.get_mut(t)) {
                *m += n;
            }
        }
    }
}

/// The types that the units of `y` get, of which the search chose `set`: where they are chosen together
/// and are of no use here, the lowest will do.
fn all_types(y: &Yield, set: u8) -> u8 {
    let n = match y.mask & how::BITS {
        _ if y.n < 2 => return set,
        how::SAME => 1,
        how::DIFFERENT => u32::from(y.n),
        _ => return set,
    };
    let more = bits((y.mask & !how::BITS & !set).into());
    let more = more.take(n.saturating_sub(set.count_ones()) as usize);
    more.fold(set, |s, t| s | 1 << t)
}

/// `key` with the type `t`.
const fn typed(key: u16, t: usize) -> u16 {
    key & !0x0f00 | (t as u16 & 0x0f) << 8
}

/// Units still to be named.
struct Draw {
    paid: Paid,
    fits: bool,
}

impl Draw {
    /// Takes what is wanted of `have` units of `key`, and says how many.
    fn give(&mut self, out: &mut Plan, have: u16, from: u8, key: u16) -> u16 {
        let n = self.paid.n.min(have);
        self.paid.n -= n;
        self.fits &= out.pays(self.paid.depth, from, key, n);
        n
    }
}
