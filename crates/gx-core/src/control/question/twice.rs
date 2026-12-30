//! `gx-core::control::question::twice`: a payment the count over the sources pays with one thing
//! used for two costs (CR 118.3, 119.4, 601.2g, 601.2h, 602.2b).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "The judge".
//!
//! The count walks the mana abilities one after the other and does not hold what the play itself
//! takes: a hand or graveyard card, life, a permanent tapped to help or for another ability. Where
//! a mana ability takes the same thing the count can say yes to a payment nobody can make. So a
//! yes there is asked of the judge, and only its certain no ([`Answer::No`]) takes the play off the
//! list: what it does not know stays as the count has it. A play that shares nothing asks nothing.

use gx_prog::spell::{FlexPip, Leg};

use super::super::activate::{ability_of, each, mana_mask};
use super::super::cast::costmods::eased::Price;
use super::listed::play_as;
use super::listing::Purse;
use super::packed::OTHER;
use super::*;

/// The most ways to pay its symbols a play is asked about with.
const WAYS: usize = 16;

/// With fewer steps than this the search does not come to a no that it has not at once, and a board
/// so full costs the most to search: the play stays as the count has it.
const STEPS: u32 = 16;

/// The mana abilities of a board that is not full.
const SMALL: u32 = 8;

/// What a play of `seat` may spend here on all its ways and prices: half of its part, as the walk
/// and the board cost as much again.
pub(in crate::control) fn purse<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Option<Purse> {
    Purse::new(cx, seat).ok().map(Purse::half)
}

/// The engine points that make the count pay with one thing twice, or miscount what a cost part can take.
/// While one is on neither the judge nor the search is asked, so that its scenario still tests the count.
#[cfg(debug_assertions)]
const COUNT: &[&str] = &[
    "act-cost-leg-unreserved",
    "act-read-sacrifice-unreserved",
    "act-tap-leg-unreserved",
    "behold-counts-itself",
    "cast-behold-no-hand",
    "cast-cost-leg-again-unkept",
    "cast-sacrifice-leg-unreserved",
    "convoke-pays-mana-ability-cost",
    "cost-with-mana-takes-what-is-taken",
    "coupled-sacked-source-adds",
    "coupled-takers-beside-tap-pay",
    "discard-cost-exiles-the-card",
    "hand-leg-takes-the-cost-card",
    "improvise-and-ability-both",
    "many-plain-taps-unpaired",
    "one-card-pays-two-discards",
    "outer-tap-leg-unread",
    "sac-leg-feeds-tap-filter",
    "sacrifice-cost-exiles-the-permanent",
    "sacrifice-cost-needs-an-untapped-one",
    "tap-alt-fodder-keeps-mana",
    "tap-cost-helper-counted-twice",
    "tap-cost-source-keeps-mana",
    "tap-cost-takes-a-tapped-permanent",
    "tap-pair-helpers-not-taken",
    "tap-pair-keeps-plain-unit",
    "tap-pay-beside-own-sacrifice",
    "tap-pay-beside-sacrificed-victim",
    "tap-sac-source-also-helps",
    "two-discard-costs-take-one",
    "two-exile-costs-take-one",
    "two-sacrifice-costs-take-one",
    "two-tap-costs-take-one",
    "x-discard-unbounded",
    "x-exile-unbounded",
    "x-life-unbounded",
    "x-sacrifice-unbounded",
];
#[cfg(not(debug_assertions))]
const COUNT: &[&str] = &[];

/// Whether a wrong engine is on whose count pays with one thing twice, or decides alone.
pub(in crate::control) fn count_alone() -> bool {
    gx_state::mutant::on("listing-counts-one-thing-twice") || gx_state::mutant::one_of(COUNT)
}

/// What a play takes besides mana that a mana ability could take too.
#[derive(Clone, Copy, Debug, Default)]
pub(in crate::control) struct Takes {
    /// Some object: a card, a permanent.
    pub objects: bool,
    /// How many objects its own cost names.
    pub n: u32,
    /// Life, at most.
    pub life: u32,
}

impl Takes {
    /// These and what the cost part `l` takes.
    pub(in crate::control) fn and(mut self, l: &Leg) -> Self {
        // What is only shown or gets counters is taken too: it has to be there still (CR 701.4a, 701.20a).
        if l.part().picked() {
            self.objects = true;
            self.n = self.n.saturating_add(l.picks().into());
        }
        if l.kind == leg::LIFE {
            self.life = self.life.saturating_add(l.n.into());
        }
        self
    }

    /// These and 2 life for each of `symbols` that life can pay (CR 107.4f).
    pub(in crate::control) fn and_symbols(mut self, symbols: &[FlexPip]) -> Self {
        let life = |p: &&FlexPip| (0..p.options()).any(|o| p.is_life(o));
        let n = symbols.iter().filter(life).count() as u32;
        self.life = self.life.saturating_add(2 * n);
        self
    }

    /// Whether a mana ability of `seat` could want some of it too: `met` is what the count's walk
    /// looked at.
    pub(in crate::control) fn shared<
        J: Journal,
        L: FullLog + ?Sized,
        G: GameStore,
        C: ChanceSource,
    >(
        self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        met: Option<&activate::Met>,
    ) -> bool {
        // Two abilities that tap what they choose, or take life, share it with each other, whatever the
        // play takes; so does a "tapped for mana" trigger with an ability that can give up its source.
        met.is_some_and(|m| {
            m.life_tight
                || m.hears_beside_legs() && activate::hearer_given_up(cx, m)
                || if self.objects {
                    m.took_any()
                } else {
                    m.taps_twice()
                }
        }) || (self.life != 0 && life_short(cx, seat, self.life))
    }
}

/// A set of slots.
pub(in crate::control) type Slots = [u32; activate::SLOT_WORDS];

/// What pays for a play with nothing used twice: the permanents of a seat that add one mana of any
/// use for `{T}` alone, or for `{T}` and one permanent to tap that is none of them; how many, and how
/// many for each type. For a cast that permanents help to pay: the first ones, and each other that
/// may help, for one generic mana.
#[derive(Clone, Copy, Debug, Default)]
pub(in crate::control) struct Sure {
    each: [u32; 6],
    all: u32,
}

impl Sure {
    /// Those of `seat` now. `others`: what may be tapped for another cost, and whether that is the
    /// help for the cast itself.
    #[cold]
    #[inline(never)]
    pub(in crate::control) fn of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        (mut others, help): (Option<Slots>, bool),
    ) -> Self {
        let mut out = Self::default();
        // What each source that taps another adds, and the cost they all share.
        let (mut pairs, mut n, mut like) = ([0u8; 8], 0, None);
        let walked = each(cx, seat, true, |cx, slot| {
            let r = cx.g.regions();
            let s = r.slots.get(usize::from(slot));
            if s.is_none_or(|s| s.status & (status::TAPPED | status::SICK) != 0) {
                return Ok(true);
            }
            let (mut mask, mut types, mut pair) = (mana_mask(cx, slot)?, 0u8, 0u8);
            while mask != 0 {
                let i = mask.trailing_zeros() as u8;
                mask &= mask - 1;
                let ab = ability_of(cx.g, &*cx.d, cx.env.derive.prog, slot, i);
                // CR 119.4: one that takes life too can take what the play has to pay.
                let sure = |a: &Ability<'_>| {
                    a.tap && a.cost == [0; 8] && activate::question::life_taken(a) == 0
                };
                let Some(ab) = ab.filter(sure) else {
                    continue;
                };
                let alone = match ab.costs {
                    [] => true,
                    [l] if l.kind == leg::TAP_UNTAPPED
                        && l.n == 1
                        && *like.get_or_insert(*l) == *l =>
                    {
                        false
                    }
                    _ => continue,
                };
                let k = activate::one_unit(cx, &ab, seat, false);
                // CR 106.6: mana for some costs only is left out.
                let any = |k: &u16| *k as u8 == 0 && mana::attr(*k) & mana::GENERIC != 0;
                let k = k.filter(any).map_or(0, |k| 1 << mana::ty(k));
                *(if alone { &mut types } else { &mut pair }) |= k;
            }
            if types != 0 {
                out.add(types);
            } else if pair != 0
                && let Some(p) = pairs.get_mut(n)
            {
                (*p, n) = (pair, n + 1);
            }
            if (types != 0 || (pair != 0 && !help))
                && let Some(w) = others
                    .as_mut()
                    .and_then(|f| f.get_mut(usize::from(slot / 32)))
            {
                *w &= !(1 << (slot % 32));
            }
            Ok(true)
        });
        if walked.is_err() {
            return Self::default();
        }
        let free = others
            .iter()
            .flatten()
            .map(|w| w.count_ones() as usize)
            .sum();
        if help {
            out.all += free as u32;
        } else {
            pairs.iter().take(n.min(free)).for_each(|&p| out.add(p));
        }
        out
    }

    /// Counts one more, of the types `types`.
    fn add(&mut self, types: u8) {
        for (t, n) in self.each.iter_mut().enumerate() {
            *n += u32::from(types >> t & 1);
        }
        self.all += 1;
    }

    /// Whether these surely pay `cost` when the play's own cost takes `n` of them: then nothing has
    /// to serve twice. A plain bound: each type asked for has enough for all that ask for a type.
    pub(in crate::control) fn pay(&self, cost: &Pips, n: u32) -> bool {
        let typed: u32 = cost[..6].iter().map(|&p| u32::from(p)).sum();
        let mut each = cost.iter().zip(&self.each);
        cost[6] == 0
            && self.all >= n + typed + u32::from(cost[7])
            && each.all(|(&p, &have)| p == 0 || have >= n + typed)
    }
}

/// Whether a cost of `own` life is more than `seat` has now (CR 119.4): a mana ability can still give
/// some first (CR 601.2g).
pub(in crate::control) fn beyond<G: GameStore>(g: &mut G, seat: u8, own: u32) -> bool {
    let have = g.regions().seats.get(usize::from(seat));
    own > have.map_or(0, |s| s.life).max(0) as u32
}

/// Whether `own` life and all the life the mana abilities of `seat` could take are more than the
/// seat has (CR 119.4).
#[cold]
#[inline(never)]
pub(in crate::control) fn life_short<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    own: u32,
) -> bool {
    let have = cx.g.regions().seats.get(usize::from(seat));
    let have = have.map_or(0, |s| s.life).max(0) as u32;
    let mut wanted = 0u32;
    let walked = each(cx, seat, true, |cx, slot| {
        let mut mask = mana_mask(cx, slot)?;
        let mut most = 0;
        while mask != 0 {
            let i = mask.trailing_zeros() as u8;
            mask &= mask - 1;
            if let Some(ab) = ability_of(cx.g, &*cx.d, cx.env.derive.prog, slot, i) {
                let n = activate::question::life_taken(&ab);
                // With no tap it can be activated again.
                most = most.max(if ab.tap || n == 0 { n } else { u32::MAX });
            }
        }
        wanted = wanted.saturating_add(most);
        Ok(wanted == 0 || wanted.saturating_add(own) <= have)
    });
    walked.is_ok() && wanted != 0 && wanted.saturating_add(own) > have
}

/// Whether the judge surely says that `seat` cannot pay for the play `code`, whichever way its cost
/// and its mana symbols `symbols` are paid (CR 118.3, 601.2b, 601.2h). `price`: of a cast.
/// `purse`: what the play still may spend ([`purse`]).
#[cold]
#[inline(never)]
pub(in crate::control) fn refuses<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    code: u32,
    symbols: &[FlexPip],
    price: Option<Price>,
    purse: &mut Purse,
) -> bool {
    if count_alone() {
        return false;
    }
    let ways = symbols
        .iter()
        .try_fold(1usize, |n, p| n.checked_mul(p.options().into()));
    let Some(ways) = ways.filter(|n| *n <= WAYS) else {
        return false;
    };
    for way in 0..OTHER {
        for nth in 0..ways {
            let choices = choices(symbols, nth);
            match ask(cx, seat, code, (way, choices), price, purse) {
                // A cost with no choice is paid one way.
                Err(Skip::NoPlay) if way != 0 => return true,
                Ok(Answer::No) => {}
                // Engine point (wrong): what the judge does not know is a no.
                Ok(Answer::Unknown(_)) if gx_state::mutant::on("listing-doubt-hides-a-play") => {}
                _ => return false,
            }
        }
    }
    true
}

/// What the judge says of `code` paid in one way, at one price, as long as `purse` lasts.
fn ask<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    code: u32,
    (way, choices): (u8, u16),
    price: Option<Price>,
    purse: &mut Purse,
) -> Result<Answer, Skip> {
    // Too little for the smallest board that holds a doubt: it need not be read.
    if purse.steps(SMALL) <= STEPS {
        return Ok(Answer::Unknown(Why::Budget));
    }
    let a = play_as(cx, seat, code, (way, Some(choices)), price)?;
    if purse.steps(a.n as u32) < STEPS {
        return Ok(Answer::Unknown(Why::Budget));
    }
    Ok(purse.says(a))
}

/// How many ways there are to pay `symbols` (CR 107.4e, 107.4f): one where there are none.
pub(super) fn ways(symbols: &[FlexPip]) -> usize {
    symbols.iter().map(|p| usize::from(p.options())).product()
}

/// The `nth` way to pay `symbols`, two bits for each.
pub(super) fn choices(symbols: &[FlexPip], mut nth: usize) -> u16 {
    let mut out = 0;
    for (i, p) in symbols.iter().enumerate() {
        let n = usize::from(p.options());
        out |= ((nth % n) as u16) << (2 * i);
        nth /= n;
    }
    out
}

impl Asked {
    /// Adds `symbols` to `cost` the way the caller chose, and the life they take ([`choices`]);
    /// [`Skip::Hybrid`] for symbols nothing was chosen for (CR 107.4e, 107.4f, 601.2b).
    pub(in crate::control) fn add_symbols(
        &mut self,
        symbols: impl Iterator<Item = FlexPip>,
        cost: &mut Pips,
    ) -> Result<(), Skip> {
        let mut life = 0;
        for (i, p) in symbols.enumerate() {
            let c = self.symbols.filter(|_| i < 8).ok_or(Skip::Hybrid)?;
            p.apply((c >> (2 * i) & 3) as u8, cost, &mut life);
        }
        // Engine point (wrong): the life a symbol takes is there for a mana ability too.
        if !gx_state::mutant::on("listing-symbol-life-is-there-for-mana") {
            self.owes_life(life);
        }
        Ok(())
    }
}
