//! `gx-core::control::activate::costs::random`: "discard `n` cards at
//! random" as a cost ([`leg::DISCARD_RANDOM`], CR 701.9b, 118.3, 602.2b).
//!
//! Each card is picked by one random result over the activator's hand as it
//! is then, less the cards already picked (a `Chance` row, `Purpose::Pick`,
//! bound their number), the hand in its zone order. The cards are discarded
//! in one batch through `act` (D4, CR 603.2c), so replacements and look-back
//! triggers see them as they see chosen discards. No decision is posed:
//! nobody chooses the card.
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
use gx_state::zone;

use super::super::super::choose::several;
use super::super::super::combat::{SlotSet, members};
use super::super::super::{Ctx, Flow, FrameRef, GameStore, StepError};
use super::super::SLOT_WORDS;
use super::{PART, Paid, event};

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
    let r = cx.g.regions();
    zone::cards_in(
        r.order,
        r.zones,
        r.index,
        r.slots,
        zone::hand(usize::from(seat)),
        r.n,
    ) >= want
}

/// A random index below `n` through the env's source, as the game's other
/// control-side results are read (`game::seating`): from a copy of the
/// store's generator for a live game, the `Chance` row's fold then advancing
/// it (03 "Randomness").
pub(in crate::control) fn pick<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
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

/// Discards the leg's cards at random in one batch (CR 701.9b, 603.2c) and moves on past the
/// leg (`nx`). A payment saved between two cards by an engine that discarded each alone has
/// them counted in `part`, and owes the rest.
pub(super) fn pay<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    (ab, l): (&Ability<'_>, &Leg),
    nx: u8,
) -> Result<Paid, StepError> {
    let at = f.at as usize;
    let part = cx.read(at + PART, 1) as u8;
    let owed = l.n.saturating_sub(u16::from(part >> 4));
    let me = super::who(cx, f, ab).1;
    let fits = fitting(cx, seat, me, l);
    let Some(taken) = draw(cx, seat, fits, owed)? else {
        return Ok(Paid::Fail);
    };
    // CR 400.7j: the card's number as it was in hand, read before it moves.
    for si in members(&taken, 0) {
        super::power_x::record_paid(cx, f, ab, l, si)?;
    }
    cx.set(at + PART, 1, u64::from(nx))?;
    let (mut n, by) = (0, event::by(cx, f, ab));
    for si in members(&taken, 0) {
        n = event::stage(cx, n, (l.kind, 1), si, by)?;
    }
    several::move_all(cx, f.at, n)?;
    Ok(Paid::On(Flow::Continue))
}

/// `owed` cards at random among those `left` of `seat`'s hand (CR 701.9b), one result for each; `None` where
/// there are fewer.
pub(in crate::control) fn draw<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    mut left: SlotSet,
    owed: u16,
) -> Result<Option<SlotSet>, StepError> {
    let mut taken: SlotSet = [0; SLOT_WORDS];
    for _ in 0..owed {
        let n = left.iter().map(|w| w.count_ones()).sum::<u32>();
        if n == 0 {
            return Ok(None);
        }
        let x = pick(cx, n)?;
        let b = cx.batch()?;
        cx.emit_with(
            &Event::chance(b, Purpose::Pick, n, x, C::FLAG).with_seat(seat),
            &[],
        )?;
        // The `x`th card left, in the hand's zone order.
        let card = (hand(cx.g, seat).iter().copied())
            .filter(|&s| holds(&left, s))
            .nth(x as usize);
        let Some(slot) = card else {
            return Ok(None);
        };
        flip(&mut left, slot);
        flip(&mut taken, slot);
    }
    Ok(Some(taken))
}

/// The cards in `seat`'s hand that pass random leg `l`.
fn fitting<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    me: u16,
    l: &Leg,
) -> SlotSet {
    let mut set: SlotSet = [0; SLOT_WORDS];
    for i in 0..hand(cx.g, seat).len() {
        if passes(cx, seat, me, l, i)
            && let Some(&slot) = hand(cx.g, seat).get(i)
        {
            flip(&mut set, slot);
        }
    }
    set
}

fn holds(set: &SlotSet, slot: u16) -> bool {
    let (w, b) = (usize::from(slot) / 32, slot % 32);
    set.get(w).is_some_and(|w| w >> b & 1 != 0)
}

fn flip(set: &mut SlotSet, slot: u16) {
    if let Some(w) = set.get_mut(usize::from(slot) / 32) {
        *w ^= 1 << (slot % 32);
    }
}
