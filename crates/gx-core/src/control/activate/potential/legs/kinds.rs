//! `gx-core::control::activate::potential::legs::kinds`: which mana ability
//! cost legs the potential counts, and how (CR 605.1a, 601.2g, 118.3, 118.10).
//!
//! Design: [05-cast-resolve.md](../../../../../../../docs/hld/05-cast-resolve.md), "Mana potential".

use gx_prog::spell::{Ability, Leg, leg};
use gx_prog::spell_legs;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use crate::control::activate::plain;
use crate::control::{Ctx, GameStore};

/// Whether leg kind `k` is a pool-budgeted object-consuming leg.
#[inline]
pub(in crate::control::activate::potential) const fn is_pool_leg(kind: u8) -> bool {
    matches!(
        kind,
        leg::SACRIFICE
            | leg::SACRIFICE_OTHER
            | leg::TAP_UNTAPPED
            | spell_legs::EXILE_FROM_GRAVEYARD
            | leg::DISCARD
            | spell_legs::EXILE_FROM_HAND
            // CR 701.61a: read as the graveyard or Food leg it stands for (`yard`).
            | spell_legs::FORAGE
    )
}
/// Whether leg kind `kind` takes chosen cards from the activator's hand (CR
/// 118.3, 602.2b, 701.9a, 406.2).
#[inline]
pub(in crate::control::activate::potential) const fn is_hand_leg(kind: u8) -> bool {
    matches!(kind, leg::DISCARD | spell_legs::EXILE_FROM_HAND)
}
/// Whether `ab` takes cards from the hand as a cost: the potential counts it
/// ([`is_pool_leg`]); automatic payment, which poses no card choice, does not.
#[inline]
pub(crate) fn takes_hand(ab: &Ability<'_>) -> bool {
    ab.costs.iter().any(|l| is_hand_leg(l.kind))
}
#[inline]
pub(in crate::control::activate::potential) fn is_free_leg(kind: u8) -> bool {
    is_pool_leg(kind)
        || (kind == leg::REMOVE_COUNTERS_SELF
            && !gx_state::mutant::on("counter-mana-potential-ignored"))
        // CR 605.1a, 601.2g, 118.3: a source that returns or exiles itself as
        // the cost is paid (`removes_self`) spends itself once, as a sacrifice does.
        || (matches!(kind, spell_legs::MOVE_SELF | spell_legs::MOVE_SELF_EXILE | spell_legs::MOVE_SELF_BOTTOM)
            && !gx_state::mutant::on("move-self-mana-potential-ignored"))
        || [
            leg::SACRIFICE_SELF,
            leg::ADD_COUNTERS_SELF,
            leg::LIFE,
            spell_legs::PAY_ENERGY,
        ]
        .contains(&kind)
        || (kind != leg::REQUIRES_SAME_NAME && is_per_ab_leg(kind))
}
/// Whether `ab` takes something from what the seat's sources share: an object
/// another leg may take (CR 118.10), life (CR 119.4), or energy (CR 107.14).
pub(crate) fn shares(ab: &Ability<'_>) -> bool {
    ab.costs
        .iter()
        .any(|l| is_pool_leg(l.kind) || l.kind == leg::LIFE || l.kind == spell_legs::PAY_ENERGY)
}
/// Whether the cost of `ab` takes another object but by tapping it (CR 118.10).
pub(crate) fn takes_untapped(ab: &Ability<'_>) -> bool {
    ab.costs
        .iter()
        .any(|l| is_pool_leg(l.kind) && l.kind != leg::TAP_UNTAPPED)
}
/// Whether `ab` carries any pool-budgeted cost leg.
#[inline]
pub(in crate::control::activate::potential) fn has_pool_leg(ab: &Ability<'_>) -> bool {
    ab.costs.iter().any(|l| is_pool_leg(l.kind))
}
#[inline]
pub(super) fn has_tap_leg(ab: &Ability<'_>) -> bool {
    ab.costs.iter().any(|l| l.kind == leg::TAP_UNTAPPED)
}
/// Whether a `!tap` mana ability `ab` is counted once per activation its
/// shared budget allows (`legs::emit_pools`): an object leg, a counter
/// removal, or a cost of life alone ([`life_only`]).
#[inline]
pub(in crate::control::activate::potential) fn has_pool_or_ctr(ab: &Ability<'_>) -> bool {
    ab.costs
        .iter()
        .any(|l| is_pool_leg(l.kind) || l.kind == leg::REMOVE_COUNTERS_SELF)
        || life_only(ab)
}
/// Whether `ab` costs life and nothing else (no per-turn limit, no other leg):
/// with no `{T}` it may be activated again while the life lasts (CR 119.4,
/// 602.2b, 605.3a), so the potential counts it once per payment its life
/// covers, not once.
#[inline]
pub(in crate::control::activate::potential) fn life_only(ab: &Ability<'_>) -> bool {
    !ab.costs.is_empty()
        && ab.costs.iter().all(|l| l.kind == leg::LIFE)
        && !gx_state::mutant::on("life-mana-counts-once")
}
#[inline]
pub(in crate::control::activate::potential) fn is_per_ab_leg(kind: u8) -> bool {
    [leg::REQUIRES_CONTROL, leg::REQUIRES_SAME_NAME].contains(&kind)
        || kind == spell_legs::COULD_PRODUCE
        || kind == spell_legs::REQUIRES_OPPONENT
        || [
            spell_legs::REQUIRES_POWER_SUM,
            spell_legs::REQUIRES_POWERS,
            spell_legs::REQUIRES_YARD,
        ]
        .contains(&kind)
        || kind == leg::ONCE_PER_TURN
        || kind == spell_legs::ONCE_EVER
        || kind == spell_legs::MAX_PER_TURN
}
#[inline]
pub(in crate::control::activate::potential) fn uncacheable_leg(ab: &Ability<'_>) -> bool {
    ab.costs.iter().any(|l| {
        is_per_ab_leg(l.kind)
            || l.kind == leg::REMOVE_COUNTERS_SELF
            || l.kind == leg::ADD_COUNTERS_SELF
    })
}
/// Whether a cost leg of `kind` takes an object a tap-pay unit or delve could
/// count too: it taps another permanent, or (unless `tap_only`) exiles a
/// graveyard card or sacrifices a permanent (`legs::claimed_pools`, CR 118.10).
pub(super) fn claims(kind: u8, tap_only: bool) -> bool {
    kind == leg::TAP_UNTAPPED
        || (!tap_only
            && matches!(
                kind,
                spell_legs::EXILE_FROM_GRAVEYARD
                    | spell_legs::FORAGE
                    | leg::SACRIFICE
                    | leg::SACRIFICE_OTHER
            ))
}
/// The permanents a walk's legs took for mana that a convoke or improvise tap
/// may not count: those a leg tapped, and those another source's leg
/// sacrificed. Mana abilities come before the tap that pays (CR 601.2g,
/// 601.2h), so a permanent that tapped to pay is no longer there to sacrifice
/// (#6407). A source its own ability sacrifices stays: its tap-pay unit and
/// that mana are one alternative (`convoke::units_slow`).
pub(super) fn taken(p: &super::Pools) -> [u32; super::SLOT_WORDS] {
    let mut out = p.tapped;
    // Engine point (CR 601.2g, 601.2h): a permanent another source's leg
    // sacrifices for mana is also counted as a tap-pay unit.
    if gx_state::mutant::on("tap-pay-beside-sacrificed-victim") {
        return out;
    }
    for ((o, s), own) in out.iter_mut().zip(&p.sac).zip(&p.own_sac) {
        *o |= s & !own;
    }
    out
}

pub(super) fn bit(set: &[u32; super::SLOT_WORDS], slot: u16) -> bool {
    set.get(usize::from(slot) / 32)
        .is_some_and(|w| w & (1 << (slot % 32)) != 0)
}
pub(super) fn set_bit(set: &mut [u32; super::SLOT_WORDS], slot: u16) {
    if let Some(w) = set.get_mut(usize::from(slot) / 32) {
        *w |= 1 << (slot % 32);
    }
}
pub(super) fn clear_bit(set: &mut [u32; super::SLOT_WORDS], slot: u16) {
    if let Some(w) = set.get_mut(usize::from(slot) / 32) {
        *w &= !(1 << (slot % 32));
    }
}

/// Takes out of `mask` the abilities of `slot` whose costs are `want`, and
/// returns them.
pub(super) fn take_same<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (slot, at): (u16, Option<(u16, u8)>),
    want: &[Leg],
    mask: &mut u64,
) -> u64 {
    let (mut same, mut scan) = (0u64, *mask);
    while scan != 0 {
        let j = scan.trailing_zeros() as u8;
        scan &= scan - 1;
        if plain::ability_in(cx, at, slot, j).is_some_and(|(ab, _)| ab.costs == want) {
            *mask &= !(1u64 << j);
            same |= 1u64 << j;
        }
    }
    same
}
