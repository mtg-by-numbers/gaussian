//! `gx-core::control::activate::potential::proved`: the one typed amount a
//! mana ability is guaranteed to add on this board (CR 605.3a, 601.2g).

use gx_prog::spell::{Ability, leg};
use gx_prog::spell_legs;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::super::costs;
use super::branch::branched_const;
use super::{Ctx, GameStore, SingleAdd, chosen_ty, single_add};

/// The one `(mana key, amount)` `ab`, an ability of the permanent in `slot`
/// controlled by `seat`, is guaranteed to add: an unbranched constant word, or
/// a branched ability's proved arm when that arm adds one constant amount of
/// one typed mana. This is the reading the mana potential takes of a source's
/// alternatives, so a caller planning a payment agrees with the engine on what
/// the source can pay. `None` when the ability proves no such single yield.
/// Read-only: nothing in the engine calls it.
#[cold]
#[inline(never)]
pub fn proved_yield<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
) -> Option<(u16, u8)> {
    let src = (chosen_ty(cx, slot), crate::mana::slot_is_snow(&*cx.d, slot));
    match single_add(ab, src) {
        SingleAdd::Const(k, amt) => Some((k, amt)),
        SingleAdd::Branched => branched_const(cx, ab, seat, src),
        SingleAdd::Other => None,
    }
}

/// The units of a mana ability that adds several, each of a type its controller
/// picks as it resolves (CR 106.1): their restriction key with no type, the
/// types as a mask, and how many. `None` for any other ability.
/// Read-only: nothing in the engine calls it.
#[cold]
#[inline(never)]
pub fn each_unit(ab: &Ability<'_>, snow: bool) -> Option<(u16, u8, u8)> {
    super::each::shape(ab, snow).map(|e| (e.key, e.mask, e.n))
}

/// Activation budget for a mana-costed mana ability `ab` of `slot` for `seat`
/// (0 if not ready, 1 if tap/self-sac/once, else counter cap or `REPEAT`).
#[cold]
#[inline(never)]
pub fn coupled_ready<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
) -> u8 {
    super::coupled::ready_cap(cx, seat, slot, ab)
}

/// How often `seat` could activate `ab` of `slot` with the objects its cost
/// takes now (CR 602.2b, 605.1a): the fewest times any of its sacrifice, tap,
/// discard or exile legs can be paid, once for an ability with `{T}` or a limit
/// on its uses, 0 when a leg cannot be paid. `taken` is called with the
/// kind of each leg that taps or sacrifices permanents and each of its
/// candidates. `chars` must be pulled.
/// Read-only: nothing in the engine calls it.
/// Counters the cost removes from its own source limit it too (CR 118.3).
#[cold]
#[inline(never)]
pub fn object_reps<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
    mut taken: impl FnMut(u8, u16),
) -> u8 {
    let once = ab.tap
        || ab
            .costs
            .iter()
            .any(|l| matches!(l.kind, leg::ONCE_PER_TURN | spell_legs::ONCE_EVER));
    let mut reps = if once { 1 } else { u8::MAX };
    let who = (
        seat,
        slot,
        costs::removes_self(ab),
        None,
        ab.tap.then_some(slot),
    );
    for l in ab.costs.iter().filter(|l| costs::takes_objects(l.kind)) {
        let (want, mut have) = (costs::takes(l), 0u16);
        costs::each_unordered(cx, l, who, |s| {
            if matches!(
                l.kind,
                leg::TAP_UNTAPPED | leg::SACRIFICE | leg::SACRIFICE_OTHER
            ) {
                taken(l.kind, s);
            }
            have += 1;
            true
        });
        reps = reps.min(u8::try_from(have / want).unwrap_or(u8::MAX));
    }
    let (counters, _) = costs::remove_reps(cx, slot, ab, 0);
    reps.min(u8::try_from(counters).unwrap_or(u8::MAX))
}
