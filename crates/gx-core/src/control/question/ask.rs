//! `gx-core::control::question::ask`: what the listing and a payment that has begun ask of the
//! payment judge (CR 601.2g, 601.2h, 602.2b, 605.3a, 734.1; #6704, #6734).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "The judge".
//!
//! The potential gives each object to one cost, in the order of one walk. Where two costs could
//! take the same object that order can be the wrong one, and a play that can be paid for is
//! hidden. The judge tries the others, so it is asked there, and only there: when nothing could
//! be needed twice, or all sources together make too little, the count was right. A yes lists
//! the play; a no, or no answer, changes nothing.

use super::super::{activate, cast};
use super::listing::Purse;
use super::*;
use crate::judge::{MANY, NO_LIMIT};
use crate::legal::{class, code};

/// Whether the judge could know better than the walk: some mana ability's cost looked at what
/// another could use, or the walk left something out. Whether that is enough: `reach::within`.
#[inline(always)]
pub(in crate::control) fn worth(met: &activate::Met) -> bool {
    met.wants() && met.contested() != 0
}

/// The engine points that break the walk or its second tries where the judge knows better. While
/// one is on the judge is not asked, so that its scenario still tests the walk.
#[cfg(debug_assertions)]
const WALK: &[&str] = &[
    "cast-cost-leg-asks-one-walk",
    "coupled-bundle-pair-first-only",
    "coupled-bundles-first-only",
    "coupled-cost-skips-ability-mana",
    "coupled-counted-adds-one",
    "coupled-filter-first-colour-only-n",
    "coupled-filter-life-ignored",
    "coupled-filter-tap-only",
    "coupled-forfeit-mask-counted",
    "coupled-left-out-unsaid",
    "coupled-pool-legs-ignored",
    "declared-attacker-always-taps-others",
    "declared-attacker-pays-nothing",
    "forage-mana-uncounted",
    "hand-leg-keeps-one-more",
    "life-spent-on-mana-that-cannot-pay",
    "move-self-mana-potential-ignored",
    "multi-unit-helper-unpaired",
    "outer-source-always-a-helper",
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
    "potential-counted-adds-one",
    "potential-each-alts-unread",
    "sac-leg-takes-coupled-source",
    "sac-outlet-spends-self-sac-source",
    "sacked-coupled-source-skipped",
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
    "tap-then-sac-counted-once",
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
    to_come: &[Yield],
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
    let (mut lost, mut p) = ([0; SLOT_WORDS], a.share(n as u32).partial());
    p.0.outlast();
    for &(x, same) in groups.iter().take(n) {
        // Every copy of it ([`Asked::outlast`]).
        let slot = p.0.objs.get(usize::from(x)).copied();
        let it = p.0.bits(|s| slot == Some(s));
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

/// Whether the judge says that `a` can be paid.
fn yes(a: Result<Asked, Skip>, purse: &mut Purse) -> bool {
    // Engine point (wrong): what one walk does not count cannot be paid.
    if gx_state::mutant::on("listing-judge-unasked") || stands_down() {
        return false;
    }
    a.is_ok_and(|a| match purse.says(a.as_asked()) {
        Answer::Yes => true,
        Answer::No => false,
        // Engine point (wrong): what the judge does not know is a yes.
        Answer::Unknown(_) => gx_state::mutant::on("listing-judge-in-doubt-lists"),
    })
}

/// Whether the cast of face `face` of the card in `slot` can be paid, its cost paid either way; a
/// spell with `{X}` in its mana cost at that cost only, at the total `at` the listing found; the mana
/// abilities read on `board`.
#[cold]
#[inline(never)]
pub(in crate::control) fn cast<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, face): (u16, u8),
    at: Option<&Pips>,
    board: cast::Reads,
) -> bool {
    let q = (slot, face, board.moved(), at.copied());
    if let Some(said) = cx.env.judge.said(&q) {
        return said;
    }
    let Ok(mut purse) = Purse::new(cx, seat) else {
        return false;
    };
    // A spell with `{X}` is asked about at that total only.
    let said = (0..if at.is_some() { 1 } else { 2 }).any(|way| {
        purse.another_way();
        let a = super::listed::cast(cx, seat, ((slot, face), way), board.moved());
        yes(a.map(|a| at.map_or(a, |t| a.at_total(*t))), &mut purse)
    });
    cx.env.judge.keep(q, said);
    said
}

/// Marks the answer for the alternative cost of a face among those a listing keeps. `cast::twice` has
/// two marks of its own there, `0x40` and `0x80`, the last beside a card and not a slot.
const ALTERNATIVE: u8 = 0x20;

/// Whether the cast of face `face` of the card in `slot` by its alternative cost can be paid, what that
/// cost takes besides mana included (CR 118.9, 601.2g, 601.2h); `at` as in [`cast`].
#[cold]
#[inline(never)]
pub(in crate::control) fn alternative<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, face): (u16, u8),
    at: Option<&Pips>,
) -> bool {
    // Engine point (wrong): only the mana cost is asked about.
    if gx_state::mutant::on("judge-alternative-cost-unasked") {
        return false;
    }
    let q = (slot, face | ALTERNATIVE, false, at.copied());
    if let Some(said) = cx.env.judge.said(&q) {
        return said;
    }
    let a = super::listed::alternative(cx, seat, (slot, face));
    let a = a.map(|a| at.map_or(a, |t| a.at_total(*t)));
    let said = Purse::new(cx, seat).is_ok_and(|mut purse| yes(a, &mut purse));
    cx.env.judge.keep(q, said);
    said
}

/// Marks the answer for a permission to cast from the graveyard, beside its face, as [`ALTERNATIVE`].
const YARD: u8 = 0x10;

/// Whether the cast of the graveyard card in `slot` by a permission of its own, `face` and
/// `mode` of its cast code, can be paid, what that cost takes besides mana included (CR 118.9, 601.2g,
/// 601.2h, 702.34a, 702.127a); `at` as in [`cast`].
#[cold]
#[inline(never)]
pub(in crate::control) fn from_yard<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, face, mode): (u16, u8, u8),
    at: Option<&Pips>,
) -> bool {
    // Engine point (wrong): the walk alone says what a graveyard cast can be paid with.
    if gx_state::mutant::on("yard-cast-judge-unasked") {
        return false;
    }
    let q = (slot, face | YARD, false, at.copied());
    if let Some(said) = cx.env.judge.said(&q) {
        return said;
    }
    let c = code(class::CAST, super::super::cast::operand(slot, face, mode));
    let a = play(cx, seat, c, 0).map(|a| at.map_or(a, |t| a.at_total(*t)));
    let said = Purse::new(cx, seat).is_ok_and(|mut purse| yes(a, &mut purse));
    cx.env.judge.keep(q, said);
    said
}

/// Whether the cast in frame `f` of `seat`, being announced, can still be paid at the total and
/// with the restricted mana `cost`: what the listing offered on the judge's yes, a step before the
/// mana window does not send another way (CR 601.2b, 118.9).
#[cold]
#[inline(never)]
pub(in crate::control) fn announced<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    who: (FrameRef, u8),
    cost: (Pips, u128),
) -> bool {
    // Engine point (wrong): the walk decides alone which way a cast is paid.
    if gx_state::mutant::on("announced-judge-unasked") {
        return false;
    }
    let a = super::listed::announced(cx, who, cost);
    yes(a, &mut Purse::whole())
}

/// Whether ability `i` of the object in `slot` can be paid for.
#[cold]
#[inline(never)]
pub(in crate::control) fn activation<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, i): (u16, u8),
) -> bool {
    let c = code(class::ACTIVATE, activate::operand(slot, i));
    let a = play(cx, seat, c, 0);
    Purse::new(cx, seat).is_ok_and(|mut purse| yes(a, &mut purse))
}

/// For the cast in frame `f` of `seat`, being announced: whether a total can surely not be paid (CR
/// 601.2b, 601.2h). `None` where nothing can be asked. `cost` as in [`announced`].
#[cold]
#[inline(never)]
pub(in crate::control) fn refuses<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    who: (FrameRef, u8),
    cost: (Pips, u128),
) -> Option<impl Fn(Pips) -> bool> {
    // Engine point (wrong): what the cost takes besides mana is counted as mana too.
    if stands_down() || gx_state::mutant::on("x-paid-by-what-the-cost-takes") {
        return None;
    }
    let a = super::listed::announced(cx, who, cost).ok()?;
    Some(move |t| {
        let total = Some(t);
        let to = Change {
            total,
            ..Change::default()
        };
        a.says(&to) == Answer::No
    })
}
