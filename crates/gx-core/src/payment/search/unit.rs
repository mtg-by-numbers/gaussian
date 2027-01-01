//! `gx-core::payment::search::unit`: what a unit of mana can pay, and the units that are alike.
//!
//! A question has at most five bills: the play's total and the mana costs of the table's rows. A
//! bill has nine groups of pips: the six types, `{S}`, generic, and one pip of either type (CR
//! 107.4e). A unit is known by its *reach*: a bit for every group of every bill that it can pay (CR
//! 106.6, 107.4h, 601.2h). Two units of the same reach are the same to the search, whatever they
//! are, and a unit whose type is still to be chosen has the reach of all its types together: it
//! pays one pip, and its type is settled then.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Packed rows".

use gx_prog::spell::{GENERIC, Pips, SNOW};
use gx_state::event::mana;

use crate::mana::{admits, any};
use crate::payment::table::{FEES, PLAIN, Play, Seat, Yield, how};

/// Groups of pips of a bill.
pub(super) const GROUPS: usize = 9;
/// The group of the pip that either of two types pays.
pub(super) const EITHER: usize = 8;
/// Bills: the play's total, then the fees by their place in a [`crate::payment::table::Row`].
pub(super) const BILLS: usize = 1 + FEES;
/// Different reaches of a question: at least those of a full pool and all plain sources.
pub(super) const KINDS: usize = mana::CELLS + PLAIN;
/// No kind: the unit pays nothing here.
pub(super) const NONE: u8 = u8::MAX;
/// The bits of the play's total in a reach.
pub(super) const TOTAL: u64 = (1 << GROUPS) - 1;

/// Entry `i` of `a`, or the default past its end.
pub(super) fn at<T: Copy + Default>(a: &[T], i: usize) -> T {
    a.get(i).copied().unwrap_or_default()
}

/// The places of the bits of `set`, the lowest first.
pub(super) fn bits(mut set: u64) -> impl Iterator<Item = usize> {
    core::iter::from_fn(move || {
        let i = set.trailing_zeros() as usize;
        (set != 0).then(|| {
            set &= set - 1;
            i
        })
    })
}

/// One mana cost of a question.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Bill {
    pub pips: Pips,
    /// Types of which any pays one pip more; 0 for no such pip.
    pub either: u8,
    /// The restricted mana it admits.
    pub admit: u128,
    /// The groups it has pips of, a bit each.
    asks: u16,
}

impl Bill {
    pub fn new(pips: Pips, either: u8, admit: u128) -> Self {
        let mut out = Self {
            pips,
            either,
            admit,
            asks: 0,
        };
        let asks = (0..GROUPS).filter(|&g| out.want(g) != 0);
        out.asks = asks.fold(0, |a, g| a | 1 << g);
        out
    }

    /// The pips of group `g`.
    pub fn want(&self, g: usize) -> u16 {
        match g {
            EITHER => u16::from(self.either != 0),
            _ => at(&self.pips, g).into(),
        }
    }

    /// The types of `mask` with which a unit of `key` pays a pip of group `g`.
    pub fn types(&self, g: usize, key: u16, mask: u8) -> u8 {
        let attr = mana::attr(key);
        let fits = match g {
            EITHER => mask & self.either,
            SNOW if attr & mana::SNOW == 0 => 0,
            GENERIC if !mana::generic(attr) => 0,
            SNOW | GENERIC => mask,
            // CR 609.4b: any mana pays for it.
            _ if any::types(self.admit, key, 0) >> g & 1 != 0 => mask,
            _ => mask & 1 << g,
        };
        if self.asks >> g & 1 != 0 && fits != 0 && admits(self.admit, key) {
            fits
        } else {
            0
        }
    }

    /// The groups that a unit of `key` pays, its type one of `mask`.
    pub fn reach(&self, key: u16, mask: u8) -> u16 {
        if self.asks == 0 || mask == 0 || !admits(self.admit, key) {
            return 0;
        }
        let has = |a: u8| u16::from(mana::attr(key) & a != 0);
        let either = u16::from(mask & self.either != 0) << EITHER;
        let mask = any::types(self.admit, key, mask);
        let generic = u16::from(mana::generic(mana::attr(key)));
        let all = u16::from(mask) | has(mana::SNOW) << SNOW | generic << GENERIC;
        (all | either) & self.asks
    }
}

/// The type of the word `w` as a mask; 0 for mana of no type (CR 106.5).
pub(super) const fn mask_of(w: u32) -> u8 {
    let ty = mana::ty(mana::key_of(w));
    if ty < mana::TYPES as u8 { 1 << ty } else { 0 }
}

/// The bills of a question.
#[derive(Clone, Copy, Debug)]
pub(super) struct Bills {
    bill: [Bill; BILLS],
}

impl Bills {
    /// The total of `play` and the fees of `seat`.
    pub fn new(seat: &Seat, play: &Play) -> Self {
        let mut bill = [Bill::default(); BILLS];
        for (i, b) in bill.iter_mut().enumerate().take(1 + usize::from(seat.fees)) {
            *b = match i.checked_sub(1) {
                None => Bill::new(play.total, 0, play.admit),
                Some(f) => {
                    let fee = at(&seat.fee, f);
                    Bill::new(fee.pips, fee.either, at(&play.fees, f))
                }
            };
        }
        Self { bill }
    }

    /// Bill `i`: 0 is the play's, others are a row's [`crate::payment::table::Row::fee`].
    pub fn get(&self, i: usize) -> Bill {
        at(&self.bill, i)
    }

    /// The reach of a unit of `key`, its type one of `mask`.
    pub fn reach(&self, key: u16, mask: u8) -> u64 {
        let each = self.bill.iter().enumerate();
        each.fold(0, |r, (i, b)| {
            r | u64::from(b.reach(key, mask)) << (GROUPS * i)
        })
    }
}

/// The bit of group `g` of bill `b` in a reach.
pub(super) const fn group(b: usize, g: usize) -> u64 {
    1 << (GROUPS * b + g)
}

/// The different reaches of a question. One that another has and more stands before it.
#[derive(Clone, Copy, Debug)]
pub(super) struct Kinds {
    reach: [u64; KINDS],
    n: usize,
}

impl Kinds {
    pub const EMPTY: Self = Self {
        reach: [0; KINDS],
        n: 0,
    };

    /// Adds `r`; `false` when there is no room.
    #[must_use]
    pub fn add(&mut self, r: u64) -> bool {
        if r == 0 || self.of(r) != NONE {
            return true;
        }
        let used = self.reach.get(..self.n).unwrap_or(&[]);
        let i = used.partition_point(|k| k.count_ones() <= r.count_ones());
        let Some(tail) = self.reach.get_mut(i..=self.n) else {
            return false;
        };
        tail.rotate_right(1);
        if let Some(k) = tail.first_mut() {
            *k = r;
        }
        self.n += 1;
        true
    }

    /// The kind of reach `r`, or [`NONE`].
    pub fn of(&self, r: u64) -> u8 {
        let used = self.reach.get(..self.n).unwrap_or(&[]);
        let i = used.iter().position(|&k| k == r && r != 0);
        i.map_or(NONE, |i| i as u8)
    }

    /// Whether every pip of bill `b`, the `i`th, has a kind that pays it.
    pub fn pay(&self, b: &Bill, i: usize) -> bool {
        let all = self.reach.iter().fold(0, |a, r| a | r);
        (0..GROUPS).all(|g| b.want(g) == 0 || all & group(i, g) != 0)
    }

    /// The reach of kind `k`; 0 for [`NONE`].
    pub fn reach(&self, k: u8) -> u64 {
        at(&self.reach, k.into())
    }

    /// The kinds with units in `units` that pay `pip`, but for those that can do all that another of
    /// them can and more: that one is the better to give.
    pub fn least(&self, units: &[u16; KINDS], pip: u64) -> u64 {
        let mut out = 0u64;
        for (k, (&r, &n)) in self.reach.iter().zip(units).enumerate().take(self.n) {
            let more = |j: usize| at(&self.reach, j) & !r == 0;
            if n != 0 && r & pip != 0 && !bits(out).any(more) {
                out |= 1 << k;
            }
        }
        out
    }
}

/// What one use of a [`Yield`] adds, by kind.
#[derive(Clone, Copy, Debug)]
pub(super) struct Gain {
    /// The kind and the units of each fixed word.
    pub words: [(u8, u8); 2],
    /// The kind of a chosen unit of each type.
    pub each: [u8; mana::TYPES],
    /// The kind of a chosen unit whose type is left open.
    pub any: u8,
    /// The chosen units.
    pub n: u8,
    /// The types a chosen unit can have.
    pub mask: u8,
    /// [`how`], [`how::EACH`] for a single unit.
    pub how: u8,
}

impl Gain {
    pub const NOTHING: Self = Self {
        words: [(NONE, 0); 2],
        each: [NONE; mana::TYPES],
        any: NONE,
        n: 0,
        mask: 0,
        how: how::EACH,
    };

    /// What `y` adds under `bills`, its reaches put into `kinds`; `None` when they do not fit.
    /// Called twice: a kind's number is good only when all are there.
    pub fn new(y: &Yield, bills: &Bills, kinds: &mut Kinds) -> Option<Self> {
        let mut out = Self::NOTHING;
        let mut kind = |key, mask| {
            let r = bills.reach(key, mask);
            kinds.add(r).then(|| kinds.of(r))
        };
        for (o, &w) in out.words.iter_mut().zip(&y.words) {
            *o = (
                kind(mana::key_of(w), mask_of(w))?,
                mana::count(w).min(255) as u8,
            );
        }
        (out.mask, out.how) = (y.mask & !how::BITS, y.mask & how::BITS);
        if y.n == 0 || out.mask == 0 {
            (out.mask, out.how) = (0, how::EACH);
            return Some(out);
        }
        out.n = y.n;
        if y.n == 1 {
            out.how = how::EACH;
        }
        for (t, e) in out.each.iter_mut().enumerate() {
            if out.mask >> t & 1 != 0 && out.how != how::EACH {
                *e = kind(y.key, 1 << t)?;
            }
        }
        if out.how == how::EACH {
            out.any = kind(y.key, out.mask)?;
        }
        Some(out)
    }

    /// Adds it to `units`, the chosen units of the types `set`; 0 where their type is left open.
    pub fn add(&self, units: &mut [u16; KINDS], set: u8) {
        let mut add = |k: u8, n: u8| {
            if let Some(u) = units.get_mut(usize::from(k)) {
                *u = u.saturating_add(n.into());
            }
        };
        for (k, n) in self.words {
            add(k, n);
        }
        if set == 0 {
            add(self.any, self.n);
        }
        for ty in bits(set.into()) {
            let n = if self.how == how::SAME { self.n } else { 1 };
            add(at(&self.each, ty), n);
        }
    }

    /// Whether any unit of it pays anything.
    pub fn any_use(&self) -> bool {
        let word = |&(k, n): &(u8, u8)| k != NONE && n != 0;
        self.words.iter().any(word)
            || self.n != 0 && (self.any != NONE || self.each.iter().any(|&k| k != NONE))
    }
}
