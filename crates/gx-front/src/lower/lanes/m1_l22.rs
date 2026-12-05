//! `gx-front::lower::lanes::m1_l22`: the M1L-22 lane's lowering. Seam stub
//! (SEAM-M1): the lane fills [`KINDS`] and [`HOOKS`] here and keeps its
//! lowering in this one file (a new `src` file needs a row in the shared
//! `cache::LOWER_SOURCES`); no shared lowering file changes.

use super::Hooks;
use crate::json::Value;
use crate::lower::{Refusal, args, kind, mech};
use gx_ir::ability::Ability;
use gx_ir::change::Change;
use gx_ir::keyword::Keyword;

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &["RuleChange::CombatGroup", "CombatRole::BlockedAttacker"];

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks::NONE;

/// "Clues you control have exalted" (CR 702.83a, 613.1f): a granted `Mechanic`
/// that lowers to the bare keyword `Exalted` (no cost, amount or filter) is the
/// layer 6 keyword grant, so the exalted trigger counts the instance (CR
/// 702.83b). `None` for any other granted payload, which keeps its refusal
/// (`super::super::grant::change`).
pub fn granted_exalted(payload: &Value) -> Option<Result<Change, Refusal>> {
    if kind(payload) != Some("Mechanic")
        || args(payload).get("mechanic").and_then(Value::str) != Some("Exalted")
    {
        return None;
    }
    Some(match mech::ability(payload)? {
        Ok(Ability::Keyword(Keyword::Exalted)) => Ok(Change::GrantKeyword(Keyword::Exalted)),
        Ok(_) => Err("Change::GrantAbility".to_owned()),
        Err(r) => Err(r),
    })
}
