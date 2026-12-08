//! `gx-front::lower::lanes::core_link`: the CORE-2 lane's lowering (CR 607.1,
//! 607.2a, 607.3). "The cards exiled with this", read as a set out of exile
//! (`Zone { kind: Card, scope: Shared(Exile), filter: ExiledWith(Source) }`),
//! lowers to `ObjSet::Zone { Exile, filter: ExiledWith { link: 0 } }`: the
//! face's first link id, the one `m1_t10` and `gx-compile::routine::linked`
//! use. The compile half turns that set into `LINKED_SET` and writes the link
//! on the face's exile of a target.
//!
//! `ExiledWith` as a test of one object (a target filter, a static scope, a
//! filter atom) is not lowered here: `lower::filter::filter` still refuses it,
//! because a per-object test has no source to read a pool for (the static
//! reader is left, #1940). Any other source than `Source`, any other zone and
//! any further condition on the set keep today's refusal.
//!
//! The lane keeps its lowering in this one file (a new `src` file needs a row
//! in the shared `cache::LOWER_SOURCES`); no shared lowering file changes.

use super::super::{args, kind};
use super::{Answer, Hooks};
use crate::json::Value;
use gx_ir::filter::{Filter, ObjSet, Zone};

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &["ObjectFilter::ExiledWith"];

/// This lane's hooks: the set of the cards exiled with the source.
pub const HOOKS: Hooks = Hooks {
    set: Some(exiled_with),
    ..Hooks::NONE
};

/// `Zone { Card, Shared(Exile), ExiledWith(Source) }` as the linked set;
/// `None` for every other `ObjectSet`.
fn exiled_with(v: &Value) -> Answer<ObjSet> {
    if kind(v) != Some("Zone") {
        return None;
    }
    let a = args(v);
    let f = a.get("filter")?;
    if kind(f) != Some("ExiledWith") {
        return None;
    }
    let exile = a.get("scope").and_then(|s| s.get("Shared")).and_then(Value::str) == Some("Exile");
    let card = a.get("kind").and_then(Value::str) == Some("Card");
    if !(exile && card && kind(args(f)) == Some("Source")) {
        return None;
    }
    Some(Ok(ObjSet::Zone {
        zone: Zone::Exile,
        players: None,
        filter: Filter::ExiledWith { link: 0 },
    }))
}
