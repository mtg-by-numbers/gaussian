//! `gx-compile::discard`: discarding as a trigger event (CR 701.9, 603.2) as the face's trigger rows.
//!
//! | Event | Row |
//! |---|---|
//! | `Discarded { players, cards, cycled }` | `On::Discard`, the discarder's relation as the seat; `this::CYCLE` when `cycled` (CR 702.29c) |
//!
//! `cards` is any card, this card or another card (the row's relation,
//! `crate::layout::parts::this_of`), or a test of the card the engine reads
//! where the discard put it (CR 603.2, 701.9c). A row about its own card works
//! from its owner's graveyard, where the discard puts it ([`own`]; CR 702.29c,
//! 113.6b).
//!
//! A batch of discards triggers once (`flags::BATCH`), or once for each player that discards
//! (`this::PER_PLAYER`, CR 603.2c). Refused (`engine:discard batch`): the latter of cycled cards or
//! counted in a turn ([`unbatched`]).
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
/// filter on the event's object of the discard event `ev`, or of a mill (CR 701.17a). The seam's first
/// variant, `Discards`, holds a discard instruction, which is no event.
pub fn row(
    ev: &TriggerEvent,
    seat_of: fn(&PlayerSet) -> Result<u8, Refusal>,
) -> Result<(On, u8, &Filter), Refusal> {
    let (players, cards) = match ev {
        TriggerEvent::Discarded { players, cards, .. } => (players, cards),
        TriggerEvent::Mills { players, cards, .. } => {
            return Ok((On::Mills, seat_of(players)?, cards));
        }
        _ => return Err("engine:discard event".into()),
    };
    // Wrong compile (scenario mutant): any player's discard is the row's.
    let seat = if crate::toggle::on("discard-row-any-seat") {
        seat::ANY
    } else {
        seat_of(players)?
    };
    Ok((On::Discard, seat, cards))
}

/// The `this` bits of a discard event's row: the cycle mark (CR 702.29c), and the mark of "a player
/// discards one or more", once for each player (CR 603.2c).
pub fn this_bits(ev: &TriggerEvent) -> u8 {
    match ev {
        // Wrong compile (scenario mutant): once for them all.
        TriggerEvent::Discarded {
            by_player: true, ..
        }
        | TriggerEvent::Mills {
            by_player: true, ..
        } if !crate::toggle::on("discards-of-each-player-as-one") => this::PER_PLAYER,
        // Wrong compile (scenario mutant): a cycle row with no mark hears every discard.
        TriggerEvent::Discarded { cycled: true, .. }
            if !crate::toggle::on("cycle-row-hears-any-discard") =>
        {
            this::CYCLE
        }
        _ => 0,
    }
}

/// Refuses a batch of discards that is one trigger for each player (CR 603.2c) where the row has a
/// mark or a count of its own: a cycled card, "for the first time each turn".
pub fn unbatched(ev: &TriggerEvent, nth: bool) -> Result<(), Refusal> {
    match ev {
        TriggerEvent::Discarded {
            by_player: true,
            cycled,
            ..
        } if *cycled || nth => Err("engine:discard batch".into()),
        TriggerEvent::Mills {
            by_player: true, ..
        } if nth => Err("engine:mill batch".into()),
        _ => Ok(()),
    }
}

/// Whether `ev` hears its own card discarded: "when you cycle this card", "when
/// you discard this card" (CR 702.29c). The card is in a graveyard by then, so
/// the ability works from there (CR 113.6b) and never on the battlefield,
/// where no permanent is discarded (CR 701.9a).
pub fn own(ev: &TriggerEvent) -> bool {
    let ev = match ev {
        TriggerEvent::OnceEachTurn(inner) | TriggerEvent::OnceEver(inner) => inner.as_ref(),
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
