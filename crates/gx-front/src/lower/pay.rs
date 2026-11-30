//! `gx-front::lower::pay`: the pay lowering family: payments made as an instruction resolves, and the conditions on them (CR 118.1, 608.2c).
//!
//! A stub that lowers nothing: [`KINDS`] is empty and every hook returns
//! `None`, so each caller keeps today's path and today's refusal. The
//! pay family brief fills it and bumps [`VERSION`] (only its own: the
//! cache key hashes every family's, `super::families::key`).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::Refusal;
use crate::json::Value;
use gx_ir::effect::Effect;
use gx_ir::flow::Cond;

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &[];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "pay/0";

/// Whether the family takes an operation of kind `kind` with arguments
/// `a`. [`effect`] answers `None` for every other op, so those keep today's
/// arm; an op added here lowers through [`effect`] only.
pub fn takes(kind: &str, a: &Value) -> bool {
    let _ = (kind, a);
    false
}

/// The effect an operation of kind `kind` with arguments `a` lowers to, or
/// `None` for today's arm and refusal (`super::ability::effect` asks for
/// every op): `None` for an op the family does not [`takes`].
pub fn effect(kind: &str, a: &Value) -> Option<Result<Effect, Refusal>> {
    if !takes(kind, a) {
        return None;
    }
    None
}

/// The condition a `Condition` `c` that no other arm takes lowers to (a payment chosen or a player who did something, CR 608.2c), or `None` for today's `Condition::` refusal (`super::flow::condition`).
pub fn cond(c: &Value) -> Option<Result<Cond, Refusal>> {
    let _ = c;
    None
}
