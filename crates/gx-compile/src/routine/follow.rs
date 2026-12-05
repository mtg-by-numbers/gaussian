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
//! The object the triggering event's subject became needs the `FOLLOW` op,
//! which no executor runs yet (`exec_routes`): `ObjRef::EventDestination`
//! keeps its refusal.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::targets;
use crate::filter::Refusal;
use gx_ir::{
    effect::Body,
    filter::{Filter, ObjRef, ObjSet, Zone},
};

/// The set `ObjRef::SourceBecame` stands for: the graveyard's one card that is
/// the source's own.
pub(super) fn source_became() -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Graveyard,
        players: None,
        filter: Filter::SameObject(ObjRef::SourceCard),
    }
}

/// CR 400.7: an object a move made is read only after that move.
pub(super) fn check_late(b: &Body) -> Result<(), Refusal> {
    match targets::became_early(b) {
        0 => Ok(()),
        _ => Err("compile:object after a move before the move".into()),
    }
}
