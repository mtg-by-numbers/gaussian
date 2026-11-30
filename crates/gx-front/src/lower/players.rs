//! `gx-front::lower::players`: the players lowering family: instructions done for each player, and the players they name (CR 608.2c, 101.4).
//!
//! A stub that lowers nothing: [`KINDS`] is empty and every hook returns
//! `None`, so each caller keeps today's path and today's refusal. The
//! players family brief fills it and bumps [`VERSION`] (only its own: the
//! cache key hashes every family's, `super::families::key`).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::Refusal;
use crate::json::Value;
use gx_ir::effect::Effect;
use gx_ir::filter::PlayerRef;

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &[];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "players/0";

/// The effect a body instruction `i` of kind `ForEachPlayer` lowers to, or `None` for today's `Instruction::<kind>` refusal (`super::flow::instruction`).
pub fn instruction(i: &Value) -> Option<Result<Effect, Refusal>> {
    let _ = i;
    None
}

/// The player a `PlayerRef` `p` that no other arm takes lowers to (a bound or affected player), or `None` for today's `PlayerRef::` refusal (`super::filter::player_ref`).
pub fn player(p: &Value) -> Option<Result<PlayerRef, Refusal>> {
    let _ = p;
    None
}
