//! `gx-front::lower::cda`: the cda lowering family: characteristic-defining abilities (CR 604.3, 613.3).
//!
//! A stub that lowers nothing: [`KINDS`] is empty and every hook returns
//! `None`, so each caller keeps today's path and today's refusal. The
//! cda family brief fills it and bumps [`VERSION`] (only its own: the
//! cache key hashes every family's, `super::families::key`).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::Refusal;
use crate::json::Value;
use gx_ir::change::Change;

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &[];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "cda/0";

/// The change a static's `Change` `c` that no other arm takes lowers to, or `None` for today's `Change::` refusal (`super::statics`, `super::effects`).
pub fn change(c: &Value) -> Option<Result<Change, Refusal>> {
    let _ = c;
    None
}
