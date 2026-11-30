//! `gx-front::lower::modal`: the modal lowering family: modal spells, one mode chosen as the spell is cast (CR 700.2a, 601.2b).
//!
//! A stub that lowers nothing: [`KINDS`] is empty and every hook returns
//! `None`, so each caller keeps today's path and today's refusal. The
//! modal family brief fills it and bumps [`VERSION`] (only its own: the
//! cache key hashes every family's, `super::families::key`).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::Refusal;
use crate::json::Value;
use gx_ir::ability::Ability;

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &[];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "modal/0";

/// The ability a `Spell` ability's arguments `x` whose announcement has
/// modes lower to, or `None` for today's `ModeSelection` refusal
/// (`super::ability::ability`).
pub fn spell(x: &Value) -> Option<Result<Ability, Refusal>> {
    let _ = x;
    None
}
