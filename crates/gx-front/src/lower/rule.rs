//! `gx-front::lower::rule`: the rule lowering family: rule-changing static effects, such as what may attack or block (CR 613.11, 508.1).
//!
//! A stub that lowers nothing: [`KINDS`] is empty and every hook returns
//! `None`, so each caller keeps today's path and today's refusal. The
//! rule family brief fills it and bumps [`VERSION`] (only its own: the
//! cache key hashes every family's, `super::families::key`).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::Refusal;
use crate::json::Value;
use gx_ir::change::Change;

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &[];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "rule/0";

/// The change a static's `Change` `c` of kind `Rule` lowers to, or `None` for today's `Change::Rule` refusal (`super::statics`, `super::effects`).
pub fn change(c: &Value) -> Option<Result<Change, Refusal>> {
    let _ = c;
    None
}
