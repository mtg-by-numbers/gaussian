//! `gx-core::control::activate::costs::discard_hand`: "discard your hand" as a
//! cost ([`spell_legs::DISCARD_HAND`], CR 701.9a, 118.3, 602.2b).
//!
//! Every card of the activator's hand moves to its owner's graveyard in one
//! batch through `act` (D4), so replacements see each card and a "whenever you
//! discard" trigger sees each card and the batch once (CR 603.2c). No decision
//! is posed, and an empty hand pays the leg with nothing moving (CR 118.3
//! asks only for what the cost names), so the leg is always payable.
//!
//! Cost: only an ability with the leg reaches this module; one pass over the
//! activator's hand.

use gx_state::event::Event;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest};

use super::super::super::step::{self, Proposed};
use super::super::super::{Ctx, Flow, FrameRef, GameStore, StepError};
use super::{PART, Paid};

/// How many cards `seat` holds.
pub(super) fn hand_len<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> usize {
    let r = cx.g.regions();
    zone::segment(r.order, r.zones, r.index, zone::hand(usize::from(seat))).len()
}

/// Whether the leg can be paid by `seat`: an empty hand pays it (CR 118.3).
pub(super) fn payable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> bool {
    // Engine point (CR 118.3): wrong, an empty hand cannot pay it.
    !(gx_state::mutant::on("discard-hand-needs-a-card") && hand_len(cx, seat) == 0)
}

/// Discards the whole hand of `seat` as one batch and moves past the leg
/// (`nx`). A batch every row of which a replacement skips fails the cost.
pub(super) fn pay<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    nx: u8,
) -> Result<Paid, StepError> {
    cx.set(f.at as usize + PART, 1, u64::from(nx))?;
    let to = pack_dest(zone::graveyard(usize::from(seat)), Pos::Top);
    let r = cx.g.regions();
    let n = zone::segment(r.order, r.zones, r.index, zone::hand(usize::from(seat))).len();
    // Engine point (CR 701.9a, 118.3): "your hand" is every card, not one.
    let take = if gx_state::mutant::on("discard-hand-takes-one") {
        n.min(1)
    } else {
        n
    };
    for i in 0..take {
        let r = cx.g.regions();
        let hand = zone::segment(r.order, r.zones, r.index, zone::hand(usize::from(seat)));
        let Some(&slot) = hand.get(i) else { break };
        let incarnation = r.slots.get(usize::from(slot)).map_or(0, |s| s.incarnation);
        let o = ObjRef { slot, incarnation };
        step::stage(cx, i, Event::zone_move(0, o.to_u32(), to, Cause::Discard))?;
    }
    // CR 118.3: no cards is nothing to move, and the cost is paid.
    Ok(match step::propose(cx, f.at, take)? {
        Proposed::Done(0) if take > 0 => Paid::Fail,
        _ => Paid::On(Flow::Continue),
    })
}
