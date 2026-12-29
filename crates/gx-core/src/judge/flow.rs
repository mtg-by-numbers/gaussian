//! `gx-core::judge::flow`: whether the mana made pays every mana cost and the total, each cost
//! from mana made before it (CR 601.2g, 602.2b, 605.3a, 106.6).
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md), "The judge".
//!
//! A matching of units to pips. A unit pays one pip; a cost of an activation already made takes
//! only units there before it, one of an activation still to come takes any but its own mana, and
//! the total takes any. So for a finished order it is exact, and for one still open it says no
//! only when no way of going on pays.

use gx_prog::spell::{GENERIC, SNOW};
use gx_state::event::mana;

use super::fees;
use super::{Question, Step, Use, Yield, fee_of, use_of};
use crate::mana::{accepts, admits, any, type_mask};

/// Kinds of units, and kinds of pips, one matching holds.
const LOTS: usize = 48;
const NEEDS: usize = 64;
/// When: before the activation of this number, for one still to come, or as the total is paid.
const LATER: u8 = 254;
const LAST: u8 = 255;
/// No single activation.
const NOBODY: u8 = u8::MAX;

/// `n` units of `key`, each any type in `mask`, there from `at` on, made by ability `by`.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Lot {
    key: u16,
    mask: u8,
    at: u8,
    by: u8,
    n: u16,
}

/// `n` pips of a cost paid at `at`, of ability `by`: `pip` a place of `Pips`, any of the types
/// `mask` for a typed one.
#[derive(Clone, Copy, Default)]
struct Need {
    admit: u128,
    pip: u8,
    mask: u8,
    at: u8,
    by: u8,
    n: u8,
    /// An ability that turns mana into mana that pays it can still be activated before.
    turned: bool,
}

struct Flow {
    lots: [Lot; LOTS],
    needs: [Need; NEEDS],
    l: usize,
    d: usize,
    took: [[u8; LOTS]; NEEDS],
    /// The lots that pay each need, the needs that took of each lot, and what is left of it.
    from: [u64; NEEDS],
    takers: [u64; LOTS],
    room: [u16; LOTS],
    /// The lots with something left.
    open: u64,
    /// Something did not fit.
    full: bool,
}

/// Whether the pool and what `steps` and the activations `reps` still to come make pay all their
/// mana costs and `q`'s total less `generic` generic pips; `None` when it does not fit. With
/// `turns` the abilities only their mana cost limits may turn any unit too.
pub(super) fn fits(
    q: &Question<'_>,
    steps: &[Step],
    reps: &[u8],
    turns: bool,
    generic: u32,
) -> Option<bool> {
    let mut f = Flow {
        lots: [Lot::default(); LOTS],
        needs: [Need::default(); NEEDS],
        l: 0,
        d: 0,
        took: [[0; LOTS]; NEEDS],
        from: [0; NEEDS],
        takers: [0; LOTS],
        room: [0; LOTS],
        open: 0,
        full: false,
    };
    for w in q.pool {
        f.lot(&word(w), 1, (0, NOBODY));
        f.full |= mana::count(w) > u8::MAX.into();
    }
    let mut now = 0;
    for s in steps {
        let u = use_of(q, s.by);
        for _ in 0..s.times {
            if fee_of(q, &u).is_some() {
                f.fee(q, &u, 1, (now, NOBODY));
                now += 1;
            }
            f.lot(&u.add, 1, (if u.late { LAST } else { now }, NOBODY));
        }
        f.full |= now >= LATER;
    }
    for (i, (u, &r)) in q.uses.iter().zip(reps).enumerate().filter(|x| *x.1.1 > 0) {
        // Of two activations of one ability, one may pay for the other.
        let by = if r == 1 { i as u8 } else { NOBODY };
        f.fee(q, u, r, (LATER, by));
        f.lot(&u.add, r, (if u.late { LAST } else { LATER }, by));
    }
    let mut total = q.total;
    if let Some(g) = total.get_mut(GENERIC) {
        *g = g.saturating_sub(u8::try_from(generic).unwrap_or(u8::MAX));
    }
    f.pips(&total, q.admit, 1, (LAST, NOBODY));
    if turns {
        let made = |u: &Use| fees::turns(q, u).then_some(u.add);
        for y in q.uses.iter().filter_map(made) {
            let l = [word(y.words[0]), word(y.words[1]), y];
            let pays = |d: &Need| l.iter().any(|y| y.n > 0 && d.takes(y.key, y.mask, true));
            let open = f.needs.iter_mut().filter(|d| d.at >= LATER);
            open.for_each(|d| d.turned |= pays(d));
        }
    }
    (!f.full).then(|| f.fill())
}

/// A mana word as units of one type.
fn word(w: u32) -> Yield {
    let key = mana::key_of(w);
    Yield {
        key,
        mask: type_mask(key),
        n: mana::count(w).min(u8::MAX.into()) as u8,
        ..Yield::default()
    }
}

impl Need {
    /// Whether a unit of `key` and the types `mask` pays one of these pips: `mana`, or else what a tap
    /// helps with, which is spent as what it is (CR 609.4b, 702.51a).
    fn takes(&self, key: u16, mask: u8, mana: bool) -> bool {
        let pip = usize::from(self.pip);
        let mask = if mana {
            any::types(self.admit, key, mask)
        } else {
            mask
        };
        let kind = if pip == SNOW || pip == GENERIC {
            accepts(pip, key, mask)
        } else {
            self.mask & mask != 0
        };
        kind && admits(self.admit, key)
    }

    /// Whether a unit of `l` can pay one of these pips.
    fn from(&self, l: &Lot) -> bool {
        let there = match self.at {
            LAST => true,
            LATER => l.at != LAST && (l.at != LATER || l.by == NOBODY || l.by != self.by),
            at => l.at <= at,
        };
        // What helps is there as the total is paid, and no sooner.
        let mana = l.at != LAST;
        there && (self.takes(l.key, l.mask, mana) || (self.turned && mana))
    }
}

impl Flow {
    /// `times` activations that add `y`.
    fn lot(&mut self, y: &Yield, times: u8, (at, by): (u8, u8)) {
        for w in y.words.into_iter().filter(|&w| mana::count(w) > 0) {
            self.lot(&word(w), times, (at, by));
        }
        if y.n == 0 || times == 0 {
            return;
        }
        let n = u16::from(y.n) * u16::from(times);
        let new = Lot {
            key: y.key,
            mask: y.mask,
            at,
            by,
            n,
        };
        let held = self.lots.iter_mut().take(self.l);
        let same = |o: &&mut Lot| Lot { n, ..**o } == new;
        if let Some(o) = held.into_iter().find(same) {
            o.n = o.n.saturating_add(n);
        } else if let Some(o) = self.lots.get_mut(self.l) {
            *o = new;
            self.l += 1;
        } else {
            self.full = true;
        }
    }

    /// The mana cost of `times` activations of `u`.
    fn fee(&mut self, q: &Question<'_>, u: &Use, times: u8, at: (u8, u8)) {
        let Some(fee) = fee_of(q, u) else {
            return;
        };
        self.pips(&fee.pips, fee.admit, times, at);
        if fee.either != 0 {
            self.need(fee.admit, (0, fee.either), times, at);
        }
    }

    fn pips(&mut self, p: &[u8; 8], admit: u128, times: u8, at: (u8, u8)) {
        for (i, &n) in p.iter().enumerate() {
            self.need(admit, (i as u8, 1 << i), n.saturating_mul(times), at);
        }
    }

    fn need(&mut self, admit: u128, (pip, mask): (u8, u8), n: u8, (at, by): (u8, u8)) {
        if n == 0 {
            return;
        }
        match self.needs.get_mut(self.d) {
            Some(d) => {
                *d = Need {
                    admit,
                    pip,
                    mask,
                    at,
                    by,
                    n,
                    turned: false,
                };
                self.d += 1;
            }
            None => self.full = true,
        }
    }

    /// Whether every pip finds a unit.
    fn fill(&mut self) -> bool {
        for (l, (lot, room)) in self
            .lots
            .iter()
            .zip(&mut self.room)
            .enumerate()
            .take(self.l)
        {
            *room = lot.n;
            self.open |= u64::from(lot.n > 0) << l;
            let needs = self.needs.iter().zip(&mut self.from).take(self.d);
            needs.for_each(|(d, from)| *from |= u64::from(d.from(lot)) << l);
        }
        (0..self.d).all(|d| {
            let mut n = self.needs.get(d).map_or(0, |d| d.n);
            for l in bits(at(&self.from, d)) {
                let k = at(&self.room, l).min(n.into()) as u8;
                self.give(d, l, k);
                n -= k;
            }
            (0..n).all(|_| self.augment(d))
        })
    }

    /// Need `d` takes `k` units of `l`, which has them.
    fn give(&mut self, d: usize, l: usize, k: u8) {
        let took = self.took.get_mut(d).and_then(|t| t.get_mut(l));
        let lot = self.room.get_mut(l).zip(self.takers.get_mut(l));
        if let (Some(took), Some((room, takers)), true) = (took, lot, k > 0) {
            *took += k;
            *room -= u16::from(k);
            *takers |= 1 << d;
            self.open &= !(u64::from(*room == 0) << l);
        }
    }

    /// Need `d` gives a unit of `l` back.
    fn back(&mut self, d: usize, l: usize) {
        let took = self.took.get_mut(d).and_then(|t| t.get_mut(l));
        let lot = self.room.get_mut(l).zip(self.takers.get_mut(l));
        if let (Some(took), Some((room, takers))) = (took, lot) {
            *took -= 1;
            *room += 1;
            *takers &= !(u64::from(*took == 0) << d);
            self.open |= 1 << l;
        }
    }

    /// One more unit for `d`: a free one, else by moving what others took along a path.
    fn augment(&mut self, d: usize) -> bool {
        // Each need reached, with the one it gives a unit to and which.
        let mut prev = [(0u8, 0u8); NEEDS];
        let mut queue = [0u8; NEEDS];
        let (mut head, mut tail, mut seen, mut met) = (0, 1, 1u64 << (d & 63), 0u64);
        if let Some(first) = queue.first_mut() {
            *first = d as u8;
        }
        while head < tail {
            let i = usize::from(at(&queue, head));
            head += 1;
            let lots = at(&self.from, i) & !met;
            if let Some(l) = bits(lots & self.open).next() {
                self.shift(&prev, (d, i), l);
                return true;
            }
            met |= lots;
            for l in bits(lots) {
                let new = at(&self.takers, l) & !seen;
                seen |= new;
                for j in bits(new) {
                    if let (Some(p), Some(q)) = (prev.get_mut(j), queue.get_mut(tail)) {
                        (*p, *q) = ((i as u8, l as u8), j as u8);
                        tail += 1;
                    }
                }
            }
        }
        false
    }

    /// Gives need `i` a unit of `l`, and each need on the way to `d` what the one after it had.
    fn shift(&mut self, prev: &[(u8, u8); NEEDS], (d, mut i): (usize, usize), l: usize) {
        self.give(i, l, 1);
        while i != d {
            let (p, l) = prev.get(i).copied().unwrap_or((d as u8, 0));
            self.back(i, l.into());
            i = p.into();
            self.give(i, l.into(), 1);
        }
    }
}

fn at<T: Copy + Default>(of: &[T], i: usize) -> T {
    of.get(i).copied().unwrap_or_default()
}

/// The places of the bits set.
fn bits(mut set: u64) -> impl Iterator<Item = usize> {
    core::iter::from_fn(move || {
        let at = (set != 0).then(|| set.trailing_zeros() as usize);
        set &= set.wrapping_sub(1);
        at
    })
}
