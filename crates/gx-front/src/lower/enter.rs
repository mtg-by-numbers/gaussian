//! `gx-front::lower::enter`: the enter lowering family: a permanent's replacement effects on how it enters (CR 614.1c, 614.12).
//!
//! A stub that lowers nothing: [`KINDS`] is empty and every hook returns
//! `None`, so each caller keeps today's path and today's refusal. The
//! enter family brief fills it and bumps [`VERSION`] (only its own: the
//! cache key hashes every family's, `super::families::key`).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::Refusal;
use crate::json::Value;
use gx_ir::ability::Ability;

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &[];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "enter/0";

/// The ability a `Replacement` ability's arguments `x` lower to, or `None`
/// for today's `Ability::Replacement` refusal (`super::ability::ability`).
pub fn ability(x: &Value) -> Option<Result<Ability, Refusal>> {
    let _ = x;
    None
}
