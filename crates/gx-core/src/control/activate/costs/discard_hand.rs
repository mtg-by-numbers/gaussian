//! `gx-core::control::activate::costs::discard_hand`: "discard your hand" as a
//! cost ([`spell_legs::DISCARD_HAND`], CR 701.9a, 118.3, 602.2b).
//!
//! Every card of the activator's hand moves to its owner's graveyard in one
//! batch through `act` (D4), so replacements see each card and a "whenever you
//! discard" trigger sees each card and the batch once (CR 603.2c). No decision
//! is posed, and an empty hand pays the leg with nothing moving (CR 118.3
//! asks only for what the cost names). One card in it that can't be discarded
//! leaves the whole cost unpayable (CR 614.17b), as a permanent does for
//! [`super::sacrifice_all`].
//!
//! Cost: only an ability with the leg reaches this module; one pass over the
//! activator's hand, and one more to ask each card in a program with a card that
//! forbids a move.

use gx_prog::spell::{Ability, leg};
use gx_prog::spell_legs;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::zone;

use super::super::super::{Ctx, FrameRef, GameStore, StepError};
use super::{PART, Paid, Whose, cant_give, event, gives_watched};

/// How many cards `seat` holds.
pub(super) fn hand_len<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> usize {
    let r = cx.g.regions();
    zone::cards_in(
        r.order,
        r.zones,
        r.index,
        r.slots,
        zone::hand(usize::from(seat)),
        r.n,
    )
}

/// Whether the leg can be paid by `seat`: an empty hand pays it (CR 118.3), a hand with
/// a card that can't be discarded doesn't (CR 614.17b).
pub(super) fn payable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    whose: Whose,
) -> bool {
    // Engine point (CR 118.3): wrong, an empty hand cannot pay it.
    if gx_state::mutant::on("discard-hand-needs-a-card") && hand_len(cx, seat) == 0 {
        return false;
    }
    // Engine point (CR 614.17b): wrong, the cards that can go pay the cost.
    let seg_len = {
        let r = cx.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::hand(usize::from(seat))).len()
    };
    !gives_watched(cx, leg::DISCARD)
        || gx_state::mutant::on("discard-hand-pays-with-the-rest")
        || (0..seg_len).all(|i| {
            let r = cx.g.regions();
            let hand = zone::segment(r.order, r.zones, r.index, zone::hand(usize::from(seat)));
            let card = hand.get(i).copied().filter(|&si| {
                r.slots
                    .get(usize::from(si))
                    .is_some_and(|s| !zone::no_card(s, r.n))
            });
            !card.is_some_and(|si| cant_give(cx, (leg::DISCARD, 1), usize::from(si), (seat, whose)))
        })
}

/// Discards the whole hand of `seat` as one batch and moves past the leg
/// (`nx`). A card that can't be discarded fails the cost, though the others
/// could go (CR 614.17b).
pub(super) fn pay<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'_>,
    (seat, nx): (u8, u8),
) -> Result<Paid, StepError> {
    if !payable(cx, seat, Whose::Now) {
        return Ok(Paid::Fail);
    }
    cx.set(f.at as usize + PART, 1, u64::from(nx))?;
    let seg_len = {
        let r = cx.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::hand(usize::from(seat))).len()
    };
    // Engine point (CR 701.9a, 118.3): "your hand" is every card, not one.
    let one = gx_state::mutant::on("discard-hand-takes-one");
    let (mut staged, by) = (0, event::by(cx, f, ab));
    for i in 0..seg_len {
        let r = cx.g.regions();
        let hand = zone::segment(r.order, r.zones, r.index, zone::hand(usize::from(seat)));
        let Some(&slot) = hand.get(i) else { break };
        if r.slots
            .get(usize::from(slot))
            .is_some_and(|s| zone::no_card(s, r.n))
        {
            continue;
        }
        let part = (spell_legs::DISCARD_HAND, 1);
        staged = event::stage(cx, staged, part, usize::from(slot), by)?;
        if one {
            break;
        }
    }
    // CR 118.3: no cards is nothing to move, and the cost is paid.
    super::propose_all(cx, f, staged)
}
