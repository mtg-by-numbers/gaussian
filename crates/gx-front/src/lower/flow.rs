//! `gx-front::lower::flow`: the flow lowering family: conditions, "if" and "you may" instructions and intervening "if" (CR 608.2c, 608.2d, 603.4).
//!
//! A stub that lowers nothing: [`KINDS`] is empty and every hook returns
//! `None`, so each caller keeps today's path and today's refusal. The
//! flow family brief fills it and bumps [`VERSION`] (only its own: the
//! cache key hashes every family's, `super::families::key`).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::Refusal;
use crate::json::Value;
use gx_ir::effect::Effect;

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &[];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "flow/0";

/// The effect a body instruction `i` that is not an `Effect` lowers to (an
/// `If`, an `Optional`; CR 608.2c, 608.2d), or `None` for today's
/// `Instruction::<kind>` refusal (`super::ability::body`).
pub fn instruction(i: &Value) -> Option<Result<Effect, Refusal>> {
    let _ = i;
    None
}

/// The leading `Effect::Intervening` a triggered ability's non-null
/// `intervening_if` condition `c` lowers to (CR 603.4), or `None` for
/// today's `shape:intervening if` refusal (`super::ability::triggered`).
pub fn intervening(c: &Value) -> Option<Result<Effect, Refusal>> {
    let _ = c;
    None
}
