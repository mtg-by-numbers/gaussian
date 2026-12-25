//! `gx-front::lower::lanes::player_cant`: "players can't gain life" and "players can't draw cards"
//! as a static (CR 101.2, 119.7, 121.3). `lower::statics` lowers the change; this lane says where
//! the two actions are lowered: in a static whose every change prohibits one bare action. In any
//! other place, and with a limit beside the action, they keep their refusal.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::Hooks;
use crate::json::Value;
use crate::lower::{args, kind};

/// The parser kinds this lane lowers everywhere: none.
pub const KINDS: &[&str] = &[];

/// This lane's hook.
pub const HOOKS: Hooks = Hooks {
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// The bare action the change `c` prohibits ("GainLife").
fn bare(c: &Value) -> Option<&str> {
    if kind(c) != Some("PlayerRule") {
        return None;
    }
    match args(c).obj()? {
        [(k, action)] if k == "Prohibit" => action.str(),
        _ => None,
    }
}

/// Whether `changes` is non-empty and every change prohibits bare `GainLife` or `Draw`.
pub(in crate::lower) fn all_bare_gain_or_draw(changes: &[Value]) -> bool {
    !changes.is_empty()
        && changes
            .iter()
            .all(|c| matches!(bare(c), Some("GainLife" | "Draw")))
}

/// Whether `k` is an action the static `a` prohibits.
fn exempt(mut a: &Value, k: &str) -> bool {
    let Some(action @ ("GainLife" | "Draw")) = k.strip_prefix("PlayerAction::") else {
        return false;
    };
    while kind(a) == Some("WithPresentation") {
        let Some(inner) = args(a).get("ability") else {
            return false;
        };
        a = inner;
    }
    let changes = (kind(a) == Some("Static"))
        .then(|| args(a).get("changes").and_then(Value::arr))
        .flatten()
        .unwrap_or(&[]);
    changes.iter().all(|c| bare(c).is_some()) && changes.iter().any(|c| bare(c) == Some(action))
}
