//! `gx-front::lower::lanes::m1_t16`: the M1T-16 lane's lowering, "[objects]
//! target player controls" (CR 115.1, 109.5).
//!
//! | Parser kind | IR | CR |
//! |---|---|---|
//! | `ControlledBy(One(Target { slot: k }))` | `Filter::Controller(Relation::TargetPlayer(k))` | 115.1, 109.5 |
//! | `ControlledBy(One(EventSubject))` | `Filter::Controller(Relation::EventSubject)` | 603.2 |
//!
//! The relation hook answers only for a player chosen as target slot `k`;
//! every other player set keeps the shared lowering. `OwnedBy` does not ask
//! the hook, so "target player owns" keeps refusing. The compile reads the
//! relation where a routine walks a set (`gx-compile::routine::guards`); a
//! target, static or count site refuses it by name. "That player controls"
//! (the triggering event's player) is read by a triggered ability's target
//! only (`gx-compile::layout::parts::xtarget`); every other site refuses it.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::super::filter::target_index;
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::{args, kind};
use gx_ir::filter::Relation;

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &[];

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    relation: Some(relation),
    ..Hooks::NONE
};

/// `One(Target { slot: k })` as the relation to target player `k`, and
/// `One(EventSubject)` as the relation to the triggering event's player;
/// `None` for every other player set.
fn relation(v: &Value) -> Answer<Relation> {
    if kind(v) != Some("One") {
        return None;
    }
    let p = args(v);
    match kind(p) {
        Some("Target") => Some(target_index(args(p)).map(Relation::TargetPlayer)),
        Some("EventSubject") => Some(Ok(Relation::EventSubject)),
        _ => None,
    }
}
