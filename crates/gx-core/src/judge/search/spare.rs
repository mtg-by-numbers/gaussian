//! `gx-core::judge::search::spare`: what of a question can be ruled out by counting: abilities that
//! nothing can pay for, and objects that costs need more often than there are of them.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "The judge".
//!
//! All of it is a bound from above: what is ruled out here pays in no order (CR 118.3, 601.2g,
//! 602.2b).

use gx_prog::spell::SNOW;
use gx_state::event::mana;

use super::super::{How, Take, USES, Use, Yield, fee_of};
use super::{Gain, Search, at, own, put};
use crate::mana::{admits, type_mask};

/// An ability that could still be activated: which, how many activations of it cost none of the
/// objects looked at, and how many of them one more costs.
type Way = (u8, u32, u32);

impl Search<'_> {
    /// Finds the abilities that are [`Self::dead`]: all but those whose costs the pool, those
    /// without a mana cost, and the ones found so make every type for.
    pub(super) fn kill(&mut self) {
        let q = self.q;
        let word = |w: u32| {
            if mana::count(w) == 0 {
                0
            } else {
                type_mask(mana::key_of(w))
            }
        };
        let made = |y: &Yield| {
            let words = y.words.iter().fold(0, |m, &w| m | word(w));
            words | if y.n == 0 { 0 } else { y.mask }
        };
        let fed = |u: &Use, have: u8| {
            fee_of(q, u).is_none_or(|f| {
                let pips = f.pips.iter().take(mana::TYPES).enumerate();
                let mut typed = pips.filter(|&(_, &n)| n > 0);
                typed.all(|(i, _)| have >> i & 1 != 0) && (f.either == 0 || f.either & have != 0)
            })
        };
        let (mut have, mut was) = (q.pool.iter().fold(0, |m, &w| m | word(w)), None);
        while was != Some(have) {
            was = Some(have);
            self.dead = 0;
            for (i, u) in q.uses.iter().enumerate() {
                if fed(u, have) && self.works(u.obj.into()) {
                    have |= made(&u.add);
                } else {
                    self.dead |= 1 << (i & 63);
                }
            }
        }
    }

    /// Rules out the abilities that help with nothing: neither the total nor a mana cost admits what
    /// one adds (CR 106.6), and it gives up no object and gives no life. Each would only be tried.
    #[inline(always)]
    pub(super) fn idle(&mut self) {
        let mut gains = self.gain.iter().take(self.q.uses.len());
        if gains.any(|g| g.all == 0) {
            self.useless();
        }
    }

    #[cold]
    #[inline(never)]
    fn useless(&mut self) {
        // Engine point (wrong): they are tried, and no work may be left for those that pay.
        if gx_state::mutant::on("judge-tries-mana-of-no-use") {
            return;
        }
        let q = self.q;
        let pays = |k: u16| admits(q.admit, k) || q.fees.iter().any(|f| admits(f.admit, k));
        for (i, u) in q.uses.iter().enumerate() {
            let mut words = u.add.words.iter().filter(|&&w| mana::count(w) != 0);
            // What it adds, not what is left of that past its own mana cost: it may change the type.
            let mana = u.add.generic != 0
                || u.add.n != 0 && pays(u.add.key)
                || words.any(|&w| pays(mana::key_of(w)));
            let gone = u.leaves || u.takes.iter().any(|t| t.n > 0 && t.how == How::Leave);
            if !mana && !gone && u.gives == 0 {
                self.dead |= 1 << (i & 63);
            }
        }
    }

    /// The sets [`Self::spares`] looks at: what each part of a cost that taps, or moves away, may
    /// take, those that share an object as one, and by itself what a part of the play's own takes.
    pub(super) fn kinds(&mut self) {
        let q = self.q;
        let mut put = |leaves: bool, set: u32| {
            let same = |s: &(u32, bool)| *s == (set, leaves);
            let to = self.sets.iter_mut().find(|s| s.0 == 0 || same(s));
            if let Some(to) = to {
                *to = (set, leaves);
            }
        };
        for leaves in [false, true] {
            let of = |t: &Take| t.n > 0 && t.how != How::Yard && (t.how != How::Tap) == leaves;
            let uses = q.uses.iter().flat_map(|u| u.takes).filter(of);
            let all = || uses.clone().chain(q.own.iter().copied().filter(of));
            q.own
                .iter()
                .filter(|t| of(t))
                .for_each(|t| put(leaves, t.from));
            let mut left = all().fold(0, |s, t| s | t.from);
            while left != 0 {
                let (mut set, mut was) = (left.isolate_lowest_one(), 0);
                while was != set {
                    was = set;
                    set = all()
                        .filter(|t| t.from & was != 0)
                        .fold(was, |s, t| s | t.from);
                }
                put(leaves, set);
                left &= !set;
            }
        }
    }

    /// Whether the objects that could pay the parts of costs would do for all of them and for the
    /// total, each type for itself and all of it: an object is tapped once and moved away once (CR
    /// 118.3), so those that no cost needs make no more than the best ability makes with each.
    pub(super) fn spares(&self, most: &[u32; USES]) -> bool {
        let sets = self.sets.iter().take_while(|s| s.0 != 0);
        sets.into_iter()
            .all(|&(set, leaves)| self.spare(set, leaves, most))
    }

    /// [`Self::spares`] for the objects `from`, which costs tap or (`leaves`) move away.
    fn spare(&self, from: u32, leaves: bool, most: &[u32; USES]) -> bool {
        let here = from & self.open;
        let mut owed = 0;
        for k in 0..self.q.own.len() {
            let (n, set, how) = self.play_take(k);
            if n > 0 && how != How::Yard && (how != How::Tap) == leaves && set & !from == 0 {
                owed += u32::from(n.saturating_sub(at(&self.play, k)));
            }
        }
        let (mut ways, mut n) = ([Way::default(); USES], 0);
        for (u, (a, &m)) in self.q.uses.iter().zip(most).enumerate() {
            if m == 0 {
                continue;
            }
            let (each, paid) = self.wants(u, from, leaves);
            let once = a.tap || a.leaves;
            let cost = self.costs_more(a, (each, paid), here, leaves);
            let x = usize::from(a.obj);
            let (free, cost) = if self.tap_of(x) == own(u) || self.leave_of(x) == own(u) {
                // Settled: what its cost still takes is owed too.
                owed += cost;
                (1, 0)
            } else if cost == 0 {
                (m, 0)
            } else if once {
                (0, cost)
            } else {
                // What it was given already is for that many activations at the most.
                (paid.div_ceil(each).min(m), cost)
            };
            put(&mut ways, n, (u as u8, free, cost));
            n += 1;
        }
        let ways = ways.get(..n).unwrap_or(&[]);
        let Some(left) = here.count_ones().checked_sub(owed) else {
            return false;
        };
        let t = &self.q.total;
        let all = t.iter().map(|&n| u32::from(n)).sum();
        // Mana the total does not admit can pay the mana costs in place of other mana.
        let units = |g: &Gain| g.all + if self.fees { g.bound } else { 0 };
        self.makes(ways, left, all, units(&self.pool) + self.dug(), units)
            && (0..=SNOW)
                .filter(|&i| at(t, i) > 0 && self.turners == 0)
                .all(|i| {
                    self.makes(ways, left, at(t, i).into(), at(&self.pool.of, i), |g| {
                        at(&g.of, i)
                    })
                })
    }

    /// How many of the objects `here` one more activation of `a` costs, its own source among them:
    /// its cost takes `each`, and has `paid`, which counts for one that is activated once.
    fn costs_more(&self, a: &Use, (each, paid): (u32, u32), here: u32, leaves: bool) -> u32 {
        let mine = if leaves { a.leaves } else { a.tap };
        let me = u32::from(mine && here >> (a.obj & 31) & 1 != 0);
        let once = a.tap || a.leaves;
        me + each - if once { paid.min(each) } else { 0 }
    }

    /// Whether `ways` ([`Self::spare`]) make `need` of the units `of` counts beside the `sum`
    /// there, with `left` objects to spend.
    fn makes(
        &self,
        ways: &[Way],
        left: u32,
        need: u32,
        mut sum: u32,
        of: impl Fn(&Gain) -> u32,
    ) -> bool {
        // The most units for one object, as units and objects.
        let mut best = (0, 1);
        let (mut tap, mut obj) = (0, u8::MAX);
        for &(u, free, cost) in ways {
            // What is counted only grows.
            if sum >= need {
                return true;
            }
            let (Some(a), Some(g)) = (
                self.q.uses.get(usize::from(u)),
                self.gain.get(usize::from(u)),
            ) else {
                continue;
            };
            if a.obj != obj {
                (sum, tap, obj) = (sum + tap, 0, a.obj);
            }
            let n = of(g);
            if a.tap {
                tap = tap.max(n * free);
            } else {
                sum += n * free;
            }
            if n * best.1 > best.0 * cost && cost > 0 {
                best = (n, cost);
            }
        }
        sum + tap + best.0 * left / best.1 >= need
    }

    /// How many objects ability `u` taps, or moves away, that are all among `set`, for one
    /// activation, and how many of those it was given.
    fn wants(&self, u: usize, set: u32, leaves: bool) -> (u32, u32) {
        let parts = self.cost.get(u).into_iter().flatten();
        let parts = parts.zip(self.got.get(u).into_iter().flatten());
        parts.fold((0, 0), |(n, got), (&(each, from, how), &has)| {
            if each == 0 || how == How::Yard || (how != How::Tap) != leaves || from & !set != 0 {
                return (n, got);
            }
            (n + u32::from(each), got + u32::from(has))
        })
    }
}
