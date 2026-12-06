//! `gx-compile::routine::follow`: the card the source became (CR 400.7,
//! 603.10a, 704.5m).
//!
//! No routine holds a reference to an object the source became: a moved
//! object is a new one (CR 400.7), and `ctx.self` still names the old. The
//! source's card is found instead by the source-card atom, which compares
//! slots (`act::lki::source_card_for_resolving`: the card the source became,
//! while that exact incarnation is live in a public zone). "Return this card
//! to its owner's hand" after its host left is a loop over the graveyard for
//! that atom, so a card that was exiled instead, or moved again, is not there
//! and nothing happens (CR 400.7).
//!
//! The zone searched is the one the trigger's own event names ([`became_in`]):
//! exile for "when this is put into exile from the battlefield", the
//! graveyard for "when this dies" and for an Aura whose host left (CR 400.7e,
//! 603.6c, 603.10a). Both are public zones; a hand or a library is not, and
//! refuses `engine:source became <zone>`.
//!
//! The object the triggering event's subject became needs the `FOLLOW` op,
//! which no executor runs yet (`exec_routes`): `ObjRef::EventDestination`
//! keeps its refusal.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::targets;
use crate::filter::Refusal;
use gx_ir::{
    ability::TriggerEvent,
    effect::Body,
    filter::{Filter, ObjRef, ObjSet, Zone},
};

/// The zone the card a trigger's source became is in: the destination of the
/// event when that event is the source's own move, else its graveyard (the
/// source died with or after another object, as an Aura whose host left).
pub fn became_in(ev: &TriggerEvent) -> Zone {
    match ev {
        TriggerEvent::ZoneChange {
            to,
            objects: Filter::SameObject(ObjRef::Source),
            ..
        } if !crate::toggle::on("source-became-reads-graveyard-only") => *to,
        _ => Zone::Graveyard,
    }
}

/// The set `ObjRef::SourceBecame` stands for: the one card in `zone` (a
/// graveyard or exile) that is the source's own.
pub(super) fn source_became(zone: Zone) -> Result<ObjSet, Refusal> {
    match zone {
        Zone::Graveyard | Zone::Exile => Ok(ObjSet::Zone {
            zone,
            players: None,
            filter: Filter::SameObject(ObjRef::SourceCard),
        }),
        z => Err(format!("engine:source became {z:?}")),
    }
}

/// CR 400.7: an object a move made is read only after that move.
pub(super) fn check_late(b: &Body) -> Result<(), Refusal> {
    match targets::became_early(b) {
        0 => Ok(()),
        _ => Err("compile:object after a move before the move".into()),
    }
}

/// Whether a trigger whose routine `c` is may read the source's counters as
/// it last existed (`Expr::SubjectCountersLki`, CR 603.10a): only the
/// source's own leaves-the-battlefield row, alone (`batch` is a batch or
/// "Nth time" row), whose look-back match keeps the count of the moving slot
/// before the move is written (`gx-core::trigger::carry`). Any other row
/// refuses by name.
pub fn counters_lki(ev: &TriggerEvent, batch: bool, c: &super::Compiled) -> Result<(), Refusal> {
    let me = |f: &Filter| *f == Filter::SameObject(ObjRef::Source);
    let own = match ev {
        TriggerEvent::ZoneChange {
            from: Some(Zone::Battlefield),
            objects,
            ..
        } => me(objects),
        TriggerEvent::Leaves(objects) => me(objects),
        _ => false,
    };
    if c.reads_counters_lki && (batch || !own) {
        return Err("engine:counters as it last existed off its own leave".into());
    }
    Ok(())
}
