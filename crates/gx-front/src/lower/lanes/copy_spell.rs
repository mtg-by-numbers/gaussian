//! `gx-front::lower::lanes::copy_spell`: copy a spell or ability on the stack
//! (CR 707.10, 707.10c, 112.2).
//!
//! | `CopyOnStack` | IR |
//! |---|---|
//! | `object` a target or the source, `targets: "May"`, `times` a constant 1 to 3, one `actor`, no `card`, no `exceptions` | `Effect::CopySpell` with `retarget: true` |
//!
//! `NewTargets::Same` is no kind of this lane: a card with it keeps its refusal.
//!
//! The actor controls the copy and may be any one player (CR 112.2). Every
//! other shape refuses by name: `shape:copy spell` plus `object`, `times`,
//! `targets` (the same targets, each of them), `exceptions`, `card`, `actor`.
//!
//! Design: [11-copy-faces.md](../../../../docs/hld/11-copy-faces.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::super::filter::{obj_ref, player_set};
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::{args, kind, shape};
use gx_ir::effect::{CopySpell, Effect};
use gx_ir::filter::{ObjRef, PlayerSet};
use gx_ir::value::Value as Num;

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &["Operation::CopyOnStack", "NewTargets::May"];

/// This lane's hooks: the `CopyOnStack` operation.
pub const HOOKS: Hooks = Hooks {
    effect: Some(effect),
    ..Hooks::NONE
};

/// The member `k` of `v`, null when absent.
fn at<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// One `Operation` by kind: `CopyOnStack`, else `None`.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    (k == "CopyOnStack").then(|| {
        if !matches!(at(a, "card"), Value::Null) {
            return Err(shape("copy spell card"));
        }
        if !at(a, "exceptions").arr().is_some_and(<[Value]>::is_empty) {
            return Err(shape("copy spell exceptions"));
        }
        let spell = match obj_ref(at(a, "object")) {
            Ok(o @ (ObjRef::Target(_) | ObjRef::Source)) => o,
            _ => return Err(shape("copy spell object")),
        };
        let t = at(a, "times");
        let times = match (kind(t), args(t).int()) {
            (Some("Constant"), Some(n @ 1..=3)) => Num::Fixed(n as i32),
            _ => return Err(shape("copy spell times")),
        };
        if at(a, "targets").str() != Some("May") {
            return Err(shape("copy spell targets"));
        }
        let controller = match player_set(at(a, "actor")) {
            Ok(PlayerSet::One(p)) => p,
            _ => return Err(shape("copy spell actor")),
        };
        Ok(Effect::CopySpell(Box::new(CopySpell {
            spell,
            controller,
            times,
            retarget: true,
        })))
    })
}
