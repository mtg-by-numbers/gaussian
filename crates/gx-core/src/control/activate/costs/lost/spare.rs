//! `gx-core::control::activate::costs::lost::spare`: which candidates a cost
//! cannot spare, found once for all of them (CR 602.2b, 601.2h).
//!
//! Design: [05-cast-resolve.md](../../../../../../../docs/hld/05-cast-resolve.md),
//! "Mana potential".
//!
//! [`lost_with`](super::lost_with) asks, for each mana source, whether the cost
//! is payable without it. A leg that has more candidates than it takes can
//! spare any one of them, so no such question needs a recount: [`short`] walks
//! each leg once and keeps the candidates of those legs that can spare none.

use gx_prog::part::Takes;
use gx_prog::spell::{Ability, Leg};
use gx_prog::spell_legs;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::super::super::super::combat::{SlotSet, members};
use super::super::super::super::{Ctx, GameStore};
use super::super::super::SLOT_WORDS;
use super::super::pick::{self, fit_set};
use super::super::tap;
use super::super::{Who, each_unordered, needs_candidates, payable_without, spent};
use super::Lost;

/// The slots `ab` (source `slot`, activator `seat`) cannot be paid without:
/// gone from the battlefield in the first half, tapped in the second. `None`
/// for a cost this does not decide, which the caller asks one source at a time.
///
/// # Why it is exact
///
/// `payable_without` reads the missing slot in one place only, the candidate
/// test of a chosen or tap leg (`pick::fits_in`), where it is no candidate.
/// So for a cost that is payable with nothing missing, which is tested first,
/// every other part stays paid, and what is left is to ask each such leg
/// whether its other candidates still reach its count (or its power). With at
/// most one chosen leg no two legs share a pool, so each leg is asked alone,
/// as `payable_without` asks it: the source pays no tap leg when the ability's
/// own `{T}` taps it (CR 107.5), and a tapped slot is missing from tap legs
/// only. Left out: two or more chosen legs (Hall's condition over their union).
pub(super) fn short<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
) -> Option<Lost> {
    let picks = ab.costs.iter().filter(|l| l.part().chosen()).count();
    if picks > 1 || !payable_without(cx, seat, slot, ab, (None, None), 0) {
        return None;
    }
    let mut out = [0u32; 2 * SLOT_WORDS];
    for l in ab.costs.iter().filter(|l| needs_candidates(l.kind)) {
        let taps = l.part().taps();
        let no_me = spent(cx, (seat, slot), ab) || (taps && ab.tap);
        let who: Who = (seat, slot, no_me, None, None);
        let set = needed(cx, l, who);
        let halves = if taps { 2 } else { 1 };
        for (o, &w) in out
            .iter_mut()
            .zip(set.iter().cycle())
            .take(halves * SLOT_WORDS)
        {
            *o |= w;
        }
    }
    Some(out)
}

/// The candidates of leg `l` it cannot lose one of: all of them when there are
/// no more than it takes, else none; for a [`leg::TAP_POWER`] leg those whose
/// power the others do not make up for (CR 702.122a, 107.1b). `chars` is
/// pulled by the payment test before it. The walk stops at the first candidate
/// past the count.
fn needed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    l: &Leg,
    who: Who,
) -> SlotSet {
    if l.part().takes == Takes::Group {
        let (all, none) = (fit_set(cx, l, who), [0; SLOT_WORDS]);
        let mut set = all;
        for si in members(&all, 0) {
            let (mut rest, i) = (all, si / 32);
            rest.iter_mut()
                .skip(i)
                .take(1)
                .for_each(|w| *w &= !(1 << (si % 32)));
            if pick::group(cx, l, (&rest, &none)) != none
                && let Some(w) = set.get_mut(i)
            {
                *w &= !(1 << (si % 32));
            }
        }
        return set;
    }
    if !spell_legs::taps_power(l.kind) {
        let (mut set, mut have) = ([0u32; SLOT_WORDS], 0u32);
        each_unordered(cx, l, who, |si| {
            have += 1;
            if let Some(w) = set.get_mut(usize::from(si) / 32) {
                *w |= 1 << (si % 32);
            }
            have <= u32::from(l.n)
        });
        return if have > u32::from(l.n) {
            [0; SLOT_WORDS]
        } else {
            set
        };
    }
    let all = fit_set(cx, l, who);
    let mut power = |si| tap::power(cx, (si, who.1), l.kind).max(0);
    let total: i64 = members(&all, 0).map(&mut power).sum();
    let mut set = all;
    for si in members(&all, 0) {
        if total - power(si) >= i64::from(l.n)
            && let Some(w) = set.get_mut(si / 32)
        {
            *w &= !(1 << (si % 32));
        }
    }
    set
}
