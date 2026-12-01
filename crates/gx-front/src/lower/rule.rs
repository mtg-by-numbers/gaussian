//! `gx-front::lower::rule`: the rule lowering family: rule-changing static effects, such as what may attack or block (CR 613.11, 508.1).
//!
//! [`change`] lowers a `Change::Rule` whose `RuleChange` is a `Prohibit` of
//! `Attack`, `Block` or `BeBlocked` with no further condition: "can't
//! attack" (CR 508.1c), "can't block" and "can't be blocked" (CR 509.1b).
//! The affected set is the static's or the effect's own. Refused by shape,
//! each counted: a prohibition with a filter on who or what (`shape:rule
//! attack where`, `shape:rule block except`, `shape:blocked except`, "can't
//! be blocked except by ..."). Not in [`KINDS`], so refused by kind name:
//! `RuleChange::RequireCombat` ("attacks each combat if able", CR 508.1d,
//! 509.1c: the engine has no hook that refuses the end of a declaration),
//! `RuleChange::CombatCost` (CR 508.1h), `ObjectAction::Counter` (no
//! counterspell is built) and the other `RuleChange`s.
//!
//! Bumps [`VERSION`] (only its own: the cache key hashes every family's,
//! `super::families::key`).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Refusal, args, kind, shape};
use crate::json::Value;
use gx_ir::change::Change;
use gx_ir::rule::Rule;

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &[
    "Change::Rule",
    "RuleChange::Prohibit",
    "ObjectAction::Attack",
    "AttackDefenders::Any",
    "ObjectAction::Block",
    "ObjectAction::BeBlocked",
];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "rule/2";

/// Whether `v` is the unrestricted filter: `"Any"` or `{"kind": "Any"}`.
fn any(v: &Value) -> bool {
    v.str() == Some("Any") || kind(v) == Some("Any")
}

/// The rule a `Prohibit` of action `a` lowers to.
fn prohibit(a: &Value) -> Result<Rule, Refusal> {
    let Some([(k, v)]) = a.obj() else {
        return Err(a
            .str()
            .map_or_else(|| shape("rule prohibit"), |s| format!("ObjectAction::{s}")));
    };
    match (k.as_str(), any(v)) {
        ("Attack", true) => Ok(Rule::CantAttack),
        ("Block", true) => Ok(Rule::CantBlock),
        ("BeBlocked", true) => Ok(Rule::CantBeBlocked),
        ("Attack", false) => Err(shape("rule attack where")),
        ("Block", false) => Err(shape("rule block except")),
        ("BeBlocked", false) => Err(shape("blocked except")),
        _ => Err(format!("ObjectAction::{k}")),
    }
}

/// The change a static's `Change` `c` of kind `Rule` lowers to, or `None` for any other kind (`super::statics`, `super::effects`).
pub fn change(c: &Value) -> Option<Result<Change, Refusal>> {
    if kind(c) != Some("Rule") {
        return None;
    }
    Some(match args(c).obj() {
        Some([(k, v)]) if k.as_str() == "Prohibit" => {
            prohibit(v).map(|r| Change::Rule(Box::new(r)))
        }
        Some([(k, _)]) => Err(format!("RuleChange::{k}")),
        _ => Err(shape("rule change")),
    })
}
