//! `gx-compile::discard`: discarding as a trigger event (CR 701.9, 603.2) as the face's trigger rows.
//!
//! | Event | Row |
//! |---|---|
//! | `Discarded { players, cards, cycled }` | `On::Discard`, the discarder's relation as the seat; `this::CYCLE` when `cycled` (CR 702.29c) |
//!
//! `cards` is any card, this card or another card (the row's relation,
//! `crate::layout::parts::this_of`). A row about its own card works from its
//! owner's graveyard, where the discard puts it ([`own`]; CR 702.29c, 113.6b).
//!
//! Refused: any other test of the discarded card (`engine:discard card
//! filter`: the engine reads the card where it lies, with no `chars` row), and
//! a batch of discards (`engine:discard batch`, CR 603.2c) other than
//! `TriggerEvent::Batch(Discarded { players: One(You), cards: Filter::Any, .. })`,
//! which `flags::BATCH` deduplicates once per batch.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::filter::Refusal;
use gx_ir::ability::TriggerEvent;
use gx_ir::filter::{Filter, ObjRef, PlayerSet};
use gx_prog::spell::{On, seat, this};

/// "This card" (CR 109.2).
fn me(f: &Filter) -> bool {
    *f == Filter::SameObject(ObjRef::Source)
}

/// The program event, the player relation (`gx_prog::spell::seat`) and the
/// filter on the event's object of the discard event `ev`. The seam's first
/// variant, `Discards`, holds a discard instruction, which is no event.
pub fn row(
    ev: &TriggerEvent,
    seat_of: fn(&PlayerSet) -> Result<u8, Refusal>,
) -> Result<(On, u8, &Filter), Refusal> {
    let TriggerEvent::Discarded { players, cards, .. } = ev else {
        return Err("engine:discard event".into());
    };
    let plain = *cards == Filter::Any || me(cards) || matches!(cards, Filter::Not(b) if me(b));
    if !plain {
        return Err("engine:discard card filter".into());
    }
    // Wrong compile (scenario mutant): any player's discard is the row's.
    let seat = if crate::toggle::on("discard-row-any-seat") {
        seat::ANY
    } else {
        seat_of(players)?
    };
    Ok((On::Discard, seat, cards))
}

/// The `this` bits of a discard event's row: the cycle mark (CR 702.29c).
pub fn this_bits(ev: &TriggerEvent) -> u8 {
    match ev {
        // Wrong compile (scenario mutant): a cycle row with no mark hears every discard.
        TriggerEvent::Discarded { cycled: true, .. }
            if !crate::toggle::on("cycle-row-hears-any-discard") =>
        {
            this::CYCLE
        }
        _ => 0,
    }
}

/// Refuses a batch of discards (CR 603.2c) unless it watches a single seat
/// (`You`) for any card: `flags::BATCH` deduplicates once per batch, which
/// matches "whenever you discard one or more cards" exactly and populates the
/// event group with every card discarded in that batch.
pub fn unbatched(ev: &TriggerEvent, batch: bool) -> Result<(), Refusal> {
    if batch
        && matches!(ev, TriggerEvent::Discarded { .. })
        && !matches!(
            ev,
            TriggerEvent::Discarded {
                players: PlayerSet::One(gx_ir::filter::PlayerRef::You),
                cards: Filter::Any,
                ..
            }
        )
    {
        return Err("engine:discard batch".into());
    }
    Ok(())
}

/// Whether `ev` hears its own card discarded: "when you cycle this card", "when
/// you discard this card" (CR 702.29c). The card is in a graveyard by then, so
/// the ability works from there (CR 113.6b) and never on the battlefield,
/// where no permanent is discarded (CR 701.9a).
pub fn own(ev: &TriggerEvent) -> bool {
    let ev = match ev {
        TriggerEvent::OnceEachTurn(inner) => inner.as_ref(),
        other => other,
    };
    // Wrong compile (scenario mutant): the row stays a battlefield row.
    !crate::toggle::on("own-discard-row-on-battlefield")
        && match ev {
            TriggerEvent::Discarded {
                cards: Filter::AllOf(v),
                ..
            } => v.iter().any(me),
            TriggerEvent::Discarded { cards, .. } => me(cards),
            _ => false,
        }
}
