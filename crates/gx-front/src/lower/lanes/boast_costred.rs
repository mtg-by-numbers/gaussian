//! `gx-front::lower::lanes::boast_costred`: the kinds of a boast keyword cost
//! reduction (CR 702.142a, 601.2f, 118.7a).
//!
//! "Boast abilities you activate cost {1} less to activate for each Dragon you
//! control" is a static over the controller with one `PlayerRule::KeywordCost`
//! of the boast keyword. The static lowers through `lower::player_rule`
//! (`boast_cost`); this lane only lets the kinds that shape carries through
//! the census check, and only inside a static whose every change is that
//! exact shape, so another keyword's cost rule, another reduction or an
//! increase keeps refusing by its kind.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::Hooks;
use crate::json::Value;
use crate::lower::{args, kind};

/// None: the kinds are accepted through [`exempt`], inside the one shape.
pub const KINDS: &[&str] = &[];

/// This lane's hooks.
pub const HOOKS: Hooks = Hooks {
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// The kinds the shape carries that no family lowers on its own.
const CARRIED: [&str; 6] = [
    "PlayerRule::KeywordCost",
    "CostedKeyword::Boast",
    "KeywordCostChange::Reduce",
    "Operand::Integer",
    "Operand::List",
    "Operand::Term[CostReductionSymbol/CostReduceGeneric]",
];

/// Whether `a` is a static whose every change is a boast cost reduction.
fn holds(a: &Value) -> bool {
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        let Some(x) = args(a).get("ability") else {
            return false;
        };
        a = x;
    }
    if kind(a) != Some("Static") {
        return false;
    }
    let Some(changes) = args(a).get("changes").and_then(Value::arr) else {
        return false;
    };
    !changes.is_empty()
        && changes.iter().all(|c| {
            kind(c) == Some("PlayerRule")
                && args(c)
                    .get("KeywordCost")
                    .is_some_and(|v| crate::lower::player_rule::boast_cost(v).is_ok())
        })
}

/// Whether kind `k` is carried by a boast cost reduction in ability `a`.
fn exempt(a: &Value, k: &str) -> bool {
    CARRIED.contains(&k) && holds(a)
}
