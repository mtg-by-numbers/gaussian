//! `gx-front::lower::anyof`: the anyof lowering family: a triggered ability whose event is any of several, one ability per event (CR 603.2).
//!
//! A stub that lowers nothing: [`KINDS`] is empty and every hook returns
//! `None`, so each caller keeps today's path and today's refusal. The
//! anyof family brief fills it and bumps [`VERSION`] (only its own: the
//! cache key hashes every family's, `super::families::key`).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::Refusal;
use crate::json::Value;
use gx_ir::ability::Ability;

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &[];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "anyof/0";

/// The abilities one printed ability `a` lowers to (a trigger on any of
/// several events, CR 603.2; `super::ability::triggered` lowers the
/// ability for one event), or `None` for today's path (`super::lower`,
/// before `mech::ability`).
pub fn abilities(a: &Value) -> Option<Result<Vec<Ability>, Refusal>> {
    let _ = a;
    None
}
