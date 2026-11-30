//! `gx-front::lower::mana`: the mana lowering family: mana productions beyond the fixed ones, and restrictions on spending mana (CR 106.1, 106.12).
//!
//! A stub that lowers nothing: [`KINDS`] is empty and every hook returns
//! `None`, so each caller keeps today's path and today's refusal. The
//! mana family brief fills it and bumps [`VERSION`] (only its own: the
//! cache key hashes every family's, `super::families::key`).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::Refusal;
use crate::json::Value;
use gx_ir::effect::Effect;

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &[];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "mana/0";

/// The effect a `ManaProduction` `m` that no other arm takes lowers to, or `None` for today's `ManaProduction::` refusal (`super::ability::add_mana`, before the commander-identity family).
pub fn production(m: &Value) -> Option<Result<Effect, Refusal>> {
    let _ = m;
    None
}

/// The effect an `AddMana` operation's arguments `a` with a non-null `restriction` (`ManaUse`, `SpendAs`) lower to, or `None` for today's `shape:add mana` refusal (`super::ability::add_mana`).
pub fn restriction(a: &Value) -> Option<Result<Effect, Refusal>> {
    let _ = a;
    None
}
