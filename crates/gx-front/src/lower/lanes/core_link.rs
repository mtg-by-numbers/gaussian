//! `gx-front::lower::lanes::core_link`: the CORE-2 lane's lowering (CR 607.1,
//! 607.2a, 607.3). "The cards exiled with this", read as a set out of exile
//! (`Zone { kind: Card, scope: Shared(Exile), filter: ExiledWith(Source) }`),
//! lowers to `ObjSet::Zone { Exile, filter: ExiledWith { link: 0 } }`: the
//! face's first link id, the one `m1_t10` and `gx-compile::routine::linked`
//! use. "The creature cards exiled with this" (`AllOf` with that one member) is the
//! same set with the other tests beside the link. The compile half turns that set into `LINKED_SET` and writes the link
//! on the face's exile of a target.
//!
//! `ExiledWith` as a test of one object (a target filter, a static scope, a
//! filter atom) is not lowered here: `lower::filter::filter` still refuses it,
//! because a per-object test has no source to read a pool for (the static
//! reader is left, #1940). Any other source than `Source` and any other zone keep
//! today's refusal.
//!
//! The lane keeps its lowering in this one file (a new `src` file needs a row
//! in the shared `cache::LOWER_SOURCES`); no shared lowering file changes.

use super::{Answer, Hooks};
use crate::json::Value;
use gx_ir::filter::ObjSet;

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &["ObjectFilter::ExiledWith"];

/// This lane's hooks: the set of the cards exiled with the source.
pub const HOOKS: Hooks = Hooks {
    set: Some(exiled_with),
    ..Hooks::NONE
};

/// `Zone { Card, Shared(Exile), ExiledWith(Source) }` as the linked set, narrowed by the other
/// members of an `AllOf` beside the link; `None` for every other `ObjectSet`.
fn exiled_with(v: &Value) -> Answer<ObjSet> {
    super::linked_pick::linked_set(v)
}
