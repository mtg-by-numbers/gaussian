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

/// Whether the family takes an operation of kind `kind` with arguments
/// `a`: a search, shuffle, scry or surveil, or a move onto the battlefield
/// or of selected objects. [`effect`] answers `None` for every other op, so
/// those keep today's arm; an op added here lowers through [`effect`] only.
pub fn takes(kind: &str, a: &Value) -> bool {
    match kind {
        "Search" | "Shuffle" | "Scry" | "Surveil" => true,
        "Move" => {
            let d = a.get("destination").unwrap_or(&Value::Null);
            d.get("Battlefield").is_some()
                || d.str() == Some("Battlefield")
                || a.get("objects")
                    .and_then(|o| o.get("kind"))
                    .and_then(Value::str)
                    == Some("Selected")
        }
        _ => false,
    }
}

/// The effect an operation of kind `kind` with arguments `a` lowers to, or
/// `None` for today's arm and refusal (`super::ability::effect` asks for
/// every op): `None` for an op the family does not [`takes`], and, until
/// the family lowers them, for the ops it takes too.
pub fn effect(kind: &str, a: &Value) -> Option<Result<Effect, Refusal>> {
    if !takes(kind, a) {
        return None;
    }
    None
}
