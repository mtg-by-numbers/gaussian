//! `gx-front::lower::arith`: the arith lowering family: numbers computed from other numbers (CR 107.1).
//!
//! A stub that lowers nothing: [`KINDS`] is empty and every hook returns
//! `None`, so each caller keeps today's path and today's refusal. The
//! arith family brief fills it and bumps [`VERSION`] (only its own: the
//! cache key hashes every family's, `super::families::key`).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::Refusal;
use crate::json::Value;
use gx_ir::value::Value as Num;

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &[];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "arith/0";

/// The number an `Expr` `v` lowers to, or `None` for today's refusal by
/// its `Expr::` kind (`super::filter::number`, its last arm).
pub fn number(v: &Value) -> Option<Result<Num, Refusal>> {
    let _ = v;
    None
}
