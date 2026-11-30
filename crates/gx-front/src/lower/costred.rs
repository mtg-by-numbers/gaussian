//! `gx-front::lower::costred`: the costred lowering family: static abilities that change what spells cost (CR 601.2f, 118.7).
//!
//! A stub that lowers nothing: [`KINDS`] is empty and every hook returns
//! `None`, so each caller keeps today's path and today's refusal. The
//! costred family brief fills it and bumps [`VERSION`] (only its own: the
//! cache key hashes every family's, `super::families::key`).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::Refusal;
use crate::json::Value;
use gx_ir::ability::Ability;

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &[];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "costred/0";

/// The ability a `Static` ability's arguments `x` lower to when it changes
/// spell costs, or `None` for today's path (`super::statics::ability`).
pub fn ability(x: &Value) -> Option<Result<Ability, Refusal>> {
    let _ = x;
    None
}
