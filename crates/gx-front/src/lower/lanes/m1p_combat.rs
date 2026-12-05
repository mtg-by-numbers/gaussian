//! `gx-front::lower::lanes::m1p_combat`: the M1P-10 lane's lowering. Seam stub
//! (M1P-0a): the lane fills [`KINDS`] and [`HOOKS`] here and keeps its
//! lowering in this one file (a new `src` file needs a row in the shared
//! `cache::LOWER_SOURCES`); no shared lowering file changes.
//!
//! `PlayerRef::DefendingPlayerOf` of the ability's own source, as the
//! relation of a filter ("a creature defending player controls": a target
//! filter `ControlledBy(One(DefendingPlayerOf(Source)))`) lowers to
//! [`Relation::DefendingPlayerOfSource`] (CR 506.2, 508.1b). Any other
//! object of `DefendingPlayerOf` keeps its refusal.

use super::Hooks;
use crate::json::Value;
use crate::lower::lanes::Answer;
use crate::lower::{args, kind};
use gx_ir::filter::Relation;

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &["PlayerRef::DefendingPlayerOf"];

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    relation: Some(relation),
    ..Hooks::NONE
};

/// `One(DefendingPlayerOf(Source))` as a relation to the source's defending
/// player; `None` for every other player set.
fn relation(v: &Value) -> Answer<Relation> {
    if kind(v) != Some("One") {
        return None;
    }
    let p = args(v);
    if kind(p) != Some("DefendingPlayerOf") || kind(args(p)) != Some("Source") {
        return None;
    }
    Some(Ok(Relation::DefendingPlayerOfSource))
}
