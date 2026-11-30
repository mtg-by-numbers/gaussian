//! `gx-front::lower::cmdr`: the cmdr lowering family: mana of a commander's colour identity and the commander as an object state (CR 903.4, 903.4f).
//!
//! A stub that lowers nothing: [`KINDS`] is empty and every hook returns
//! `None`, so each caller keeps today's path and today's refusal. The
//! cmdr family brief fills it and bumps [`VERSION`] (only its own: the
//! cache key hashes every family's, `super::families::key`).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::Refusal;
use crate::json::Value;
use gx_ir::effect::Effect;
use gx_ir::filter::Filter;

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &[];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "cmdr/0";

/// The effect a `ManaProduction` `m` that no other arm takes lowers to, or
/// `None` for today's `ManaProduction::` refusal (`super::ability`,
/// `add_mana`).
pub fn mana(m: &Value) -> Option<Result<Effect, Refusal>> {
    let _ = m;
    None
}

/// The filter an `ObjectFilter::State` atom `v` lowers to, or `None` for
/// today's `ObjectFilter::State` refusal (`super::filter::filter`).
pub fn state(v: &Value) -> Option<Result<Filter, Refusal>> {
    let _ = v;
    None
}
