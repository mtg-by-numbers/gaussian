//! `gx-core::control::activate::costs::random`: "discard `n` cards at
//! random" as a cost ([`leg::DISCARD_RANDOM`], CR 701.9b, 118.3, 602.2b).
//!
//! Each card is picked by one random result over the activator's hand as it
//! is then (a `Chance` row, `Purpose::Pick`, bound the hand's size), the
//! hand in its zone order, and discarded at once through `act` (D4), so
//! replacements and look-back triggers see it as they see a chosen discard.
//! The frame's `part` byte counts the cards discarded so far in bits 4 to 7,
//! as a chosen leg's does. No decision is posed: nobody chooses the card.
//! A hand short of the cost's discards, chosen and random summed, cannot pay
//! (CR 602.2b): the listing tests it ([`payable`]), and the cost stage fails the activation if it is short.
//!
//! A leg with a filter ("discard a creature card at random") picks among the
//! hand's cards that pass it: one result bound the count of those cards, the
//! `n`th in zone order discarded (CR 701.9b, 118.3). Such a leg cannot pay if
//! the hand holds fewer passing cards than its count (CR 602.2b).
//!
//! Cost: only an ability with the leg reaches this module.

use gx_prog::spell::{Ability, Leg, leg};
use gx_state::event::{Event, Purpose, SourceFlag};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::{ChanceSource, Rng, Xoshiro256};
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest};

use super::super::super::{Ctx, Flow, FrameRef, GameStore, StepError};
use super::{PART, Paid, emit};

/// The cards in `seat`'s hand, in zone order.
fn hand<G: GameStore>(g: &mut G, seat: u8) -> &[u16] {
    let r = g.regions();
    zone::segment(r.order, r.zones, r.index, zone::hand(usize::from(seat)))
}

/// Whether the hand card at index `i` may be discarded for random leg `l`
/// (its filter, the leg read as a chosen discard of the same cards).
fn passes<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    me: u16,
    l: &Leg,
    i: usize,
) -> bool {
    let Some(&si) = hand(cx.g, seat).get(i) else {
        return false;
    };
    // Engine point (CR 701.9b, 118.3): "a creature card at random" picks any card.
    if gx_state::mutant::on("random-discard-filter-ignored") {
        return true;
    }
    let chosen = Leg {
        kind: leg::DISCARD,
        ..*l
    };
    super::fits(cx, &chosen, (seat, me, false, None, None), usize::from(si))
}

/// How many cards in `seat`'s hand pass random leg `l`.
fn matching<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    me: u16,
    l: &Leg,
) -> usize {
    let n = hand(cx.g, seat).len();
    (0..n).filter(|&i| passes(cx, seat, me, l, i)).count()
}

/// Whether `seat`'s hand holds every card the cost's discard legs take, the
/// chosen and the random together (CR 601.2h, 118.3, 602.2b): a cost is
/// payable only if all of it is, so the legs' counts are summed against the
/// one hand. A cost with no random leg is tested by its chosen legs alone.
pub(super) fn payable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, me): (u8, u16),
    legs: &[Leg],
) -> bool {
    if !legs.iter().any(|l| l.kind == leg::DISCARD_RANDOM) {
        return true;
    }
    // CR 602.2b: each filtered leg needs its own count of passing cards.
    if legs
        .iter()
        .filter(|l| l.kind == leg::DISCARD_RANDOM)
        .any(|l| matching(cx, seat, me, l) < usize::from(l.n))
    {
        return false;
    }
    let want: usize = legs
        .iter()
        .filter(|l| matches!(l.kind, leg::DISCARD | leg::DISCARD_RANDOM))
        .map(|l| usize::from(l.n))
        .sum();
    hand(cx.g, seat).len() >= want
}

/// A random index below `n` through the env's source, as the game's other
/// control-side results are read (`game::seating`): from a copy of the
/// store's generator for a live game, the `Chance` row's fold then advancing
/// it (03 "Randomness").
fn pick<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    n: u32,
) -> Result<u32, StepError> {
    if C::FLAG == SourceFlag::Rng {
        let state = Xoshiro256::from_bytes(&cx.g.regions().header.rng)
            .ok_or(StepError::Emit(gx_state::event::EmitError::Unseeded))?;
        Rng::new(state)
            .chance(Purpose::Pick, n)
            .map_err(StepError::Chance)
    } else {
        cx.env
            .chance
            .chance(Purpose::Pick, n)
            .map_err(StepError::Chance)
    }
}

/// Discards the leg's next card at random, or moves on past the leg (`nx`)
/// once its `n` cards are discarded (CR 701.9b).
pub(super) fn pay<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    (ab, l): (&Ability<'_>, &Leg),
    nx: u8,
) -> Result<Paid, StepError> {
    let at = f.at as usize;
    let part = cx.read(at + PART, 1) as u8;
    if u16::from(part >> 4) >= l.n {
        cx.set(at + PART, 1, u64::from(nx))?;
        return Ok(Paid::On(Flow::Continue));
    }
    let me = super::who(cx, f, ab).1;
    let n = matching(cx, seat, me, l);
    if n == 0 {
        return Ok(Paid::Fail);
    }
    let bound = u32::try_from(n).unwrap_or(u32::MAX);
    let x = pick(cx, bound)?;
    let b = cx.batch()?;
    cx.emit_with(
        &Event::chance(b, Purpose::Pick, bound, x, C::FLAG).with_seat(seat),
        &[],
    )?;
    // The `x`th passing card, in the hand's zone order.
    let pos = (0..hand(cx.g, seat).len())
        .filter(|&i| passes(cx, seat, me, l, i))
        .nth(x as usize);
    let Some(&slot) = pos.and_then(|i| hand(cx.g, seat).get(i)) else {
        return Ok(Paid::Fail);
    };
    let inc =
        cx.g.regions()
            .slots
            .get(usize::from(slot))
            .map_or(0, |s| s.incarnation);
    let o = ObjRef {
        slot,
        incarnation: inc,
    };
    // CR 400.7j: the card's number as it was in hand, read before it moves.
    super::power_x::record_paid(cx, f, ab, l, usize::from(slot))?;
    let moved = part.checked_add(16).ok_or(StepError::OutOfRange)?;
    cx.set(at + PART, 1, u64::from(moved))?;
    let to = pack_dest(zone::graveyard(usize::from(seat)), Pos::Top);
    emit(cx, f, &Event::zone_move(0, o.to_u32(), to, Cause::Discard))?;
    Ok(Paid::On(Flow::Continue))
}
