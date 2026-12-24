//! `gx-core::control::question::ask`: what a payment that has begun asks of the payment judge
//! (CR 601.2g, 601.2h, 602.2b, 605.3a, 734.1; #6704, #6734).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "The judge".

use super::*;
use crate::judge::{MANY, NO_LIMIT};

/// The engine points that break the walk or its second tries where the judge knows better. While
/// one is on the judge is not asked, so that its scenario still tests the walk.
#[cfg(debug_assertions)]
const WALK: &[&str] = &[
    "cast-cost-leg-asks-one-walk",
    "coupled-left-out-unsaid",
    "declared-attacker-always-taps-others",
    "declared-attacker-pays-nothing",
    "hand-leg-keeps-one-more",
    "life-spent-on-mana-that-cannot-pay",
    "multi-unit-helper-unpaired",
    "outer-source-offered",
    "own-cost-card-type-classes-dropped",
    "pay-window-each-unit-source-unread",
    "pay-window-first-pairing-only",
    "pay-window-given-source-unjudged",
    "pay-window-gone-source-only-tapped",
    "pay-window-lone-sibling-hidden",
    "pay-window-missed-taps-unsaid",
    "pay-window-short-walk-unsaid",
    "pay-window-tapped-helper-is-gone",
    "pay-window-tapped-source-is-gone",
    "sac-outlet-spends-self-sac-source",
    "self-sac-shared-cost-untraded",
    "tap-alt-never-walked",
    "tap-pair-skips-own-tapped",
    "tap-pay-either-or-untapped-mana",
    "tap-pay-kept-supply-unchecked",
    "tap-pay-leg-keeps-walk-victim",
    "tap-pay-mana-by-source-left-out",
    "tap-pay-mixes-capped",
    "tap-pay-supply-by-printed-cost",
    "tap-pick-counts-the-source",
    "tap-pick-given-source-unjudged",
    "tap-pick-lists-every-permanent",
    "tapless-tap-leg-never-paired",
];
#[cfg(not(debug_assertions))]
const WALK: &[&str] = &[];

/// Whether the judge stands down for a wrong engine of the walk ([`WALK`]).
#[inline(always)]
pub(in crate::control) fn stands_down() -> bool {
    gx_state::mutant::one_of(WALK)
}

/// Whether the judge surely says that the payment of frame `f` can no longer be made: its window
/// then offers to give it up, whatever the walk counts (CR 601.2h, 734.1).
#[cold]
#[inline(never)]
pub(in crate::control) fn cannot<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> bool {
    // Engine point (wrong): the walk decides alone.
    if stands_down() || gx_state::mutant::on("pay-window-lost-payment-not-left") {
        return false;
    }
    let asked = window(cx, f, Yield::default());
    asked.is_ok_and(|a| a.says(&Change::default()) == Answer::No)
}

/// Which of the slots `of`, objects a mana ability's cost could take, surely lose the payment of
/// frame `f` (CR 601.2g, 602.2b, 118.3); `None` where that is not known, or no object is better than
/// another. The ability adds `to_come` and its cost `hand` does `how` to the object. That this cost
/// takes more objects is left out, so only a no counts ([`Partial`]). An object that the question
/// does not name loses nothing here, nor does one whose going could turn a mana ability on or change
/// it ([`holding`]). Equal objects ([`Asked::equals`]) are asked about once.
pub(in crate::control) fn lost_with<J: Journal, L, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    to_come: Yield,
    (hand, how): (&Hand, How),
    of: &[u32; SLOT_WORDS],
) -> Option<[u32; SLOT_WORDS]>
where
    L: FullLog + ?Sized,
{
    let a = window_with(cx, f, to_come, Some(hand)).ok()?;
    let taps = how == How::Tap;
    let holding = if taps || !hand.read() {
        [0; SLOT_WORDS]
    } else {
        holding(cx).ok()?
    };
    let all: u32 = of.iter().map(|w| w.count_ones()).sum();
    let mut left = a.bits(|s| hand::has(of, s) && !hand::has(&holding, s));
    let every = left.count_ones() == all;
    // One object of each group of equal ones, and the group.
    let (mut groups, mut n) = ([(0u8, 0u32); OBJS], 0usize);
    while left != 0 {
        let x = left.trailing_zeros() as usize;
        let same = (x..OBJS).filter(|&y| left >> y & 1 != 0 && (x == y || a.equals(x, y)));
        let same = same.fold(0u32, |m, y| m | 1 << y);
        left &= !same;
        *groups.get_mut(n)? = (x as u8, same);
        n += 1;
    }
    // All are lost, or none is.
    if every && n < 2 {
        return None;
    }
    let (mut lost, p) = ([0; SLOT_WORDS], a.share(n as u32).partial());
    for &(x, same) in groups.iter().take(n) {
        let it = 1 << x;
        let after = Change {
            tapped: if taps { it } else { 0 },
            gone: if taps { 0 } else { it },
            ..Change::default()
        };
        if p.says(&after) == Answer::No {
            let slots = p.0.objs.iter().enumerate().take(p.0.k);
            for (_, &slot) in slots.filter(|(y, _)| same >> y & 1 != 0) {
                hand::mark(&mut lost, slot);
            }
        }
    }
    Some(lost)
}

impl Asked {
    /// Whether objects `x` and `y` can change places in every payment, in all that an answer reads.
    pub(super) fn equals(&self, x: usize, y: usize) -> bool {
        let both = |s: u32| s >> x & 1 == s >> y & 1;
        let limited = |x: usize| {
            let of = self.uses.iter().zip(&self.limits).take(self.n);
            of.filter(move |(u, _)| usize::from(u.obj) == x)
                .map(|(_, l)| *l != 0)
        };
        both(self.strays)
            && limited(x).eq(limited(y))
            && crate::judge::alike(&self.question(), x, y)
    }

    /// The objects equal to each ([`Self::equals`]), itself with them.
    pub(in crate::control) fn like(&self) -> [u32; OBJS] {
        let mut like = [0u32; OBJS];
        let mut left = u32::MAX >> (OBJS - self.k.clamp(1, OBJS));
        while left != 0 {
            let x = left.trailing_zeros() as usize;
            let same = (x..self.k).filter(|&y| x == y || left >> y & 1 != 0 && self.equals(x, y));
            let same = same.fold(1u32 << x, |m, y| m | 1 << y);
            left &= !same;
            for (y, l) in like.iter_mut().enumerate() {
                *l |= if same >> y & 1 != 0 { same } else { 0 };
            }
        }
        like
    }

    /// [`Self::like`], and the same number names the same ability of each: the judge does not read
    /// [`Use::tag`], and two effects that came in another order give their abilities other numbers.
    pub(in crate::control) fn twins(&self) -> [u32; OBJS] {
        let of = |x: usize| {
            let uses = self.uses.iter().zip(&self.rows).take(self.n);
            uses.filter(move |(u, _)| usize::from(u.obj) == x)
                .map(|(u, by)| (u.tag, by))
        };
        let mut twins = self.like();
        for (x, all) in twins.iter_mut().enumerate() {
            let other = |y: &usize| *all >> y & 1 != 0 && !of(x).eq(of(*y));
            *all &= !(0..self.k).filter(other).fold(0, |m, y| m | 1 << y);
        }
        twins
    }

    /// The abilities of object `x` that the question holds, a bit each.
    pub(in crate::control) fn held(&self, x: usize) -> u64 {
        let uses = self.uses.iter().zip(&self.rows).take(self.n);
        let mine = uses.filter(|(u, _)| usize::from(u.obj) == x);
        mine.flat_map(|(u, by)| core::iter::once(&u.tag).chain(by.iter().filter(|_| u.tag == MANY)))
            .fold(0, |m, &i| m | 1u64.checked_shl(i.into()).unwrap_or(0))
    }

    /// The question with ability `ability` as the only one the permanent in `slot` has.
    pub(in crate::control) fn only(mut self, slot: u16, ability: u8) -> Self {
        let rows = self.uses.iter_mut().zip(&self.rows).take(self.n);
        for (u, by) in rows.filter(|(u, _)| self.objs.get(usize::from(u.obj)) == Some(&slot)) {
            if u.tag == MANY && by.contains(&ability) {
                let types = by.iter().enumerate().filter(|(_, b)| **b == ability);
                u.add.mask &= types.fold(0, |m, (t, _)| m | 1 << t);
            } else if u.tag != ability {
                u.most = 0;
            }
        }
        self
    }

    /// Whether nothing pays any more once `ability` of the permanent in `slot` is activated,
    /// whichever object its cost takes. `false` too when that is not known: it costs mana, takes
    /// more than one object, adds a unit whose type is picked, has a limit of its own, or gives up
    /// what could be a card in the graveyard to pay with.
    pub(in crate::control) fn loses(&self, slot: u16, ability: u8) -> bool {
        self.lost(slot, ability).unwrap_or(false)
    }

    fn lost(&self, slot: u16, ability: u8) -> Option<bool> {
        let (q, obj) = (self.facts(), self.bits(|s| s == slot));
        let named = |u: &&Use| 1 << (u.obj & 31) == obj && u.tag == ability;
        let u = q.uses.iter().find(named)?;
        let mut takes = u.takes.iter().filter(|t| t.n != 0);
        let take = takes.next();
        let limited = !u.tap && !u.leaves && u.most != NO_LIMIT;
        if u.fee != 0 || u.add.n != 0 || limited || takes.next().is_some() {
            return None;
        }
        let yard = q.delve != 0 || q.own.iter().any(|t| t.n != 0 && t.how == How::Yard);
        let gives = u.leaves || take.is_some_and(|t| t.how != How::Tap);
        if gives && yard {
            return None;
        }
        let c = Change {
            add: &u.add.words,
            life: u.life.into(),
            tapped: if u.tap { obj } else { 0 },
            gone: if u.leaves { obj } else { 0 },
            ..Change::default()
        };
        let Some(take) = take else {
            return Some(self.says(&c) == Answer::No);
        };
        let taps = take.how == How::Tap;
        if take.n != 1 || !taps && !matches!(take.how, How::Leave | How::Exile) {
            return None;
        }
        let dead = |i: u32| {
            let (tapped, gone) = if taps { (1 << i, 0) } else { (0, 1 << i) };
            self.says(&Change {
                tapped: c.tapped | tapped,
                gone: c.gone | gone,
                ..c
            }) == Answer::No
        };
        let free = take.from & !c.gone & !if taps { c.tapped } else { 0 };
        Some((0..u32::BITS).filter(|i| free >> i & 1 != 0).all(dead))
    }
}
