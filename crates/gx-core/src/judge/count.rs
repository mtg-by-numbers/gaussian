//! `gx-core::judge::count`: a no by counting, for a question the search has no work left for
//! (CR 601.2g, 601.2h): what is left to tap cannot come to the units that are due.
//!
//! Each object that can be tapped gets a weight, so that no activation adds more units than the
//! objects it taps weigh. An object is tapped once, so no payment comes to more than the mana in the
//! pool and the weights of the untapped objects. Mana that nothing due can take is left out. Whether
//! the types fit otherwise is not asked, nor what an activation costs besides: both could only make
//! it less.
//!
//! Cost: a few looks at each ability, after a search that ended without an answer.

use super::search::bits;
use super::{How, NO_LIMIT, OBJS, Question, Take, Use, fee_of};
use gx_prog::spell::SNOW;
use gx_state::event::mana;

use crate::mana::any;

/// Weights are in half units: two objects tapped for one unit weigh one half each.
const UNIT: u32 = 2;

/// Whether `q` surely cannot be paid, by the count alone.
#[cold]
#[inline(never)]
pub(super) fn short(q: &Question<'_>) -> bool {
    // Engine point (wrong): a question the search gave up is not counted.
    if q.more || q.delves || gx_state::mutant::on("payment-judge-does-not-count") {
        return false;
    }
    let due = Due::of(q);
    let pool: u32 = q.pool.iter().map(|&w| due.units(w)).sum();
    left(q, &due).is_some_and(|left| UNIT * pool + left < UNIT * due.n)
}

/// The objects that can be tapped, a bit each.
fn free(q: &Question<'_>) -> u32 {
    !(q.tapped | q.gone | q.yard)
}

/// What the cost of `u` taps besides its source.
fn taps(u: &Use) -> impl Iterator<Item = Take> {
    u.takes.into_iter().filter(|t| t.n > 0 && t.how == How::Tap)
}

/// Whether the source of `u` is there, and enough is left to tap for it.
fn works(q: &Question<'_>, u: &Use) -> bool {
    let enough = |t: Take| (t.from & free(q)).count_ones() >= u32::from(t.n);
    (q.gone | q.yard) >> (u.obj & 31) & 1 == 0 && taps(u).all(enough)
}

/// The most that all abilities of `q` together can still add for what is `due`, in half units;
/// `None` when one that nothing limits adds more than it taps.
fn left(q: &Question<'_>, due: &Due) -> Option<u32> {
    let mut w = [0u32; OBJS];
    let uses = || q.uses.iter().filter(|u| works(q, u));
    for u in uses() {
        for x in taps(u).flat_map(|t| bits(t.from)) {
            raise(&mut w, x, UNIT / 2);
        }
        if u.tap && u.takes.iter().all(|t| t.n == 0) {
            raise(&mut w, u.obj.into(), due.net(q, u));
        }
    }
    // What an ability adds past the weight of the objects it taps goes to its own source, which is
    // tapped or leaves once, or is counted as often as the ability can be activated.
    let mut more = 0u32;
    for u in uses() {
        let least = |from: u32| bits(from & free(q)).filter_map(|x| w.get(x)).min();
        let part = |t: Take| least(t.from).map_or(0, |&m| m * u32::from(t.n));
        let me = w.get(usize::from(u.obj)).filter(|_| u.tap);
        let own = me.copied().unwrap_or(0);
        let gap = due
            .net(q, u)
            .saturating_sub(own + taps(u).map(part).sum::<u32>());
        match gap {
            0 => {}
            _ if u.tap => raise(&mut w, u.obj.into(), own + gap),
            _ if u.leaves => more += gap,
            _ if u.most != NO_LIMIT => more += gap * u32::from(u.most),
            _ => return None,
        }
    }
    let objects: u32 = bits(free(q)).filter_map(|x| w.get(x)).sum();
    Some(more + objects)
}

/// What is due, and which mana can be of use for it.
struct Due {
    n: u32,
    /// Any mana can: a generic pip or one of several types is due, or an ability costs mana. Or it is
    /// spent as though it were of the type that is (CR 609.4b).
    any: bool,
    /// Else that of these types, a bit each, and snow mana where `snow`.
    types: u8,
    snow: bool,
}

impl Due {
    fn of(q: &Question<'_>) -> Self {
        let asked = |i: usize| q.total.get(i).is_some_and(|&n| n > 0);
        Self {
            n: q.total.iter().map(|&n| u32::from(n)).sum(),
            any: (SNOW + 1..q.total.len()).any(asked)
                || any::any(q.admit)
                || q.uses.iter().any(|u| fee_of(q, u).is_some()),
            types: (0..mana::TYPES).fold(0, |m, i| m | u8::from(asked(i)) << i),
            snow: asked(SNOW),
        }
    }

    /// What one activation of `u` adds of it, past the mana it costs, in half units.
    fn net(&self, q: &Question<'_>, u: &Use) -> u32 {
        let fee = fee_of(q, u).map_or(0, |f| f.units());
        let words: u32 = u.add.words.iter().map(|&w| self.units(w)).sum();
        let picked = self.takes(u.add.mask, u.add.key);
        let picked = if picked { u32::from(u.add.n) } else { 0 };
        let generic = if self.any {
            u32::from(u.add.generic)
        } else {
            0
        };
        UNIT * (words + picked + generic).saturating_sub(fee)
    }

    /// Whether a unit like `key`, of a type in `mask`, can be of use.
    fn takes(&self, mask: u8, key: u16) -> bool {
        self.any || self.types & mask != 0 || self.snow && mana::attr(key) & mana::SNOW != 0
    }

    /// The units of mana word `w` that can be of use.
    fn units(&self, w: u32) -> u32 {
        let key = mana::key_of(w);
        let of_use = self.takes(1 << mana::ty(key), key);
        if of_use { mana::count(w).into() } else { 0 }
    }
}

fn raise(w: &mut [u32; OBJS], x: usize, to: u32) {
    if let Some(w) = w.get_mut(x) {
        *w = (*w).max(to);
    }
}
