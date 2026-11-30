//! `gx-front::lower::cycling`: the cycling lowering family: abilities that work from a zone other than the battlefield, such as cycling (CR 702.29).
//!
//! A stub that lowers nothing: [`KINDS`] is empty and every hook returns
//! `None`, so each caller keeps today's path and today's refusal. The
//! cycling family brief fills it and bumps [`VERSION`] (only its own: the
//! cache key hashes every family's, `super::families::key`).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::Refusal;
use crate::json::Value;
use gx_ir::ability::Ability;

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &[];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "cycling/0";

/// The ability a `Scoped` ability's arguments `x` lower to, or `None` for today's `Ability::Scoped` refusal (`super::ability::ability`).
pub fn ability(x: &Value) -> Option<Result<Ability, Refusal>> {
    let _ = x;
    None
}
