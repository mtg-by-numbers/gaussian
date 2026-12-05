//! `gx-front::lower::lanes::m1p_fight`: the M1P-12b lane's lowering.
//!
//! `Keyword { action: Fight { first, second }, actor: One(AbilityController) }`
//! ("this creature fights target creature", "target creature you control
//! fights target creature you don't control") lowers to [`Effect::Fight`]
//! with both objects lowered as object references (CR 701.14a). Any other
//! actor refuses `shape:fight actor`; an object reference the shared
//! lowering refuses keeps its refusal.

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::filter::obj_ref;
use crate::lower::{args, kind};
use gx_ir::effect::Effect;

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &["KeywordAction::Fight"];

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    effect: Some(effect),
    ..Hooks::NONE
};

/// "A fights B" (CR 701.14a); `None` for every other operation.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    let fight = a.get("action")?.get("Fight")?;
    if k != "Keyword" {
        return None;
    }
    let actor = a.get("actor").unwrap_or(&Value::Null);
    if kind(actor) != Some("One") || kind(args(actor)) != Some("AbilityController") {
        return Some(Err("shape:fight actor".into()));
    }
    let side = |s: &str| obj_ref(fight.get(s).unwrap_or(&Value::Null));
    Some((|| {
        Ok(Effect::Fight {
            a: side("first")?,
            b: side("second")?,
        })
    })())
}
