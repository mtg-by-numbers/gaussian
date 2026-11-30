//! `gx-front::lower::library`: the library lowering family: searching, shuffling, scrying, surveilling and putting onto the battlefield (CR 701.23, 701.22).
//!
//! A stub that lowers nothing: [`KINDS`] is empty and every hook returns
//! `None`, so each caller keeps today's path and today's refusal. The
//! library family brief fills it and bumps [`VERSION`] (only its own: the
//! cache key hashes every family's, `super::families::key`).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::Refusal;
use crate::json::Value;
use gx_ir::effect::Effect;

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &[];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "library/0";

/// The effect an operation of kind `kind` (`Search`, `Shuffle`, `Scry`,
/// `Surveil`, or a `Move` onto the battlefield or of selected objects)
/// with arguments `a` lowers to, or `None` for today's arm and refusal
/// (`super::ability::effect`).
pub fn effect(kind: &str, a: &Value) -> Option<Result<Effect, Refusal>> {
    let _ = (kind, a);
    None
}
