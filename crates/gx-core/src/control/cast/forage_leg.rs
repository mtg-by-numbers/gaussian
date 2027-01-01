//! `gx-core::control::cast::forage_leg`: the forage leg of a spell's required
//! additional cost ("forage or pay {B}", CR 701.61a, 118.8).
//!
//! Forage is one of two ways: exile `n` (three) cards from the caster's
//! graveyard, a pick each, or sacrifice one permanent passing the leg's
//! filter, a Food, in one pick that ends the leg. The cost's cursor counts the
//! cards exiled: once one is, only graveyard cards are offered ([`narrow`]), a
//! Food that is sacrificed is the last of the `n` ([`last`]). The leg is
//! payable with a Food, or with `n` cards ([`count`]).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use gx_prog::filter::Filter;
use gx_prog::spell::{Leg, leg};
use gx_prog::spell_legs::{EXILE_FROM_GRAVEYARD, FORAGE};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone;

use super::super::{Ctx, FrameRef, GameStore, StepError};
use super::CURSOR;

/// The leg to offer after `picked` cards are exiled: a forage that has begun
/// is only the exile of graveyard cards (CR 701.61a: the ways are not mixed).
pub(super) fn narrow(l: Leg, picked: u16) -> Leg {
    if l.kind == FORAGE && picked > 0 && !mixes() {
        Leg {
            kind: EXILE_FROM_GRAVEYARD,
            n: l.n,
            filter: Filter::ANY,
        }
    } else {
        l
    }
}

/// Mutant: a forage mixes its two ways.
pub(super) fn mixes() -> bool {
    gx_state::mutant::on("cast-forage-mixes-ways")
}

/// The leg to list or answer a pick of: [`narrow`], and at the first pick a
/// forage the graveyard cannot pay (fewer than `n` cards) is the Food alone, so
/// no card is offered that leads nowhere (CR 701.61a).
pub(super) fn offer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, seat): (ObjRef, u8),
    l: Leg,
    picked: u16,
) -> Result<Leg, StepError> {
    if l.kind != FORAGE || picked > 0 {
        return Ok(narrow(l, picked));
    }
    let yard = Leg {
        kind: EXILE_FROM_GRAVEYARD,
        n: l.n,
        filter: Filter::ANY,
    };
    let mut cards = 0u16;
    super::costs::each(cx, o, seat, &yard, |_| {
        cards = cards.saturating_add(1);
        cards < l.n
    })?;
    // Mutant: the cards are offered whatever their number.
    if cards >= l.n || gx_state::mutant::on("cast-forage-offers-short-cards") {
        return Ok(l);
    }
    Ok(Leg {
        kind: leg::SACRIFICE,
        n: 1,
        filter: l.filter,
    })
}

/// Whether the object in `si` is a card in a graveyard (not a permanent).
fn in_yard<G: GameStore>(g: &mut G, si: usize) -> bool {
    let r = g.regions();
    r.slots
        .get(si)
        .is_some_and(|s| s.zone != zone::battlefield(r.n))
}

/// How many picks forage leg `l` can make: `n` with a Food to sacrifice, else
/// the graveyard cards (CR 701.61a).
pub(super) fn count<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    seat: u8,
    l: &Leg,
) -> Result<u16, StepError> {
    let mut food = false;
    let sac = Leg {
        kind: leg::SACRIFICE,
        n: 1,
        filter: l.filter,
    };
    super::costs::each(cx, o, seat, &sac, |_| {
        food = true;
        false
    })?;
    let mut cards = 0u16;
    let yard = Leg {
        kind: EXILE_FROM_GRAVEYARD,
        n: l.n,
        filter: Filter::ANY,
    };
    super::costs::each(cx, o, seat, &yard, |_| {
        cards = cards.saturating_add(1);
        cards < l.n
    })?;
    // Mutant: the Food is the only way.
    let cards = if gx_state::mutant::on("cast-forage-sacrifice-only") {
        0
    } else {
        cards
    };
    Ok(if food { l.n } else { cards })
}

/// Before a pick of leg `l` is paid: a Food is the last pick the forage owes (CR 701.61a). It is counted as any
/// pick is, once it is paid, also where a player first chooses between two effects that replace it (CR 616.1).
pub(super) fn last<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    l: &Leg,
    food: bool,
) -> Result<(), StepError> {
    if food {
        cx.set(f.at as usize + CURSOR, 1, u64::from(l.n.saturating_sub(1)))?;
    }
    Ok(())
}

/// Wrong engine: a Food whose payment waits on a choice is one of the forage's picks, and not its last.
pub(super) fn stays_open<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    food: bool,
) -> Result<(), StepError> {
    if food && gx_state::mutant::on("cast-forage-open-after-a-choice") {
        cx.set(f.at as usize + CURSOR, 1, 0)?;
    }
    Ok(())
}

/// Whether forage pick `obj` is a permanent, a Food, and not a card.
pub(super) fn is_food<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    l: &Leg,
    obj: ObjRef,
) -> bool {
    l.kind == FORAGE && !in_yard(cx.g, usize::from(obj.slot))
}
