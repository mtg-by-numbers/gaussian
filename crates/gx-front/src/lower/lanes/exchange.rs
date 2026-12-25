//! `gx-front::lower::lanes::exchange`: "exchange control of [two permanents]" (CR 701.12b).
//!
//! `Keyword { action: ExchangeControl { first, second }, actor }` lowers to
//! [`Effect::ExchangeControl`] of the two objects as `filter::obj_ref` reads them: the source, or
//! a target. An object that reading refuses keeps its refusal.
//!
//! Design: [08-triggers.md](../../../../../docs/hld/08-triggers.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::filter::obj_ref;
use crate::lower::{args, kind, shape};
use gx_ir::effect::Effect;

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &["KeywordAction::ExchangeControl"];

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    effect: Some(effect),
    ..Hooks::NONE
};

/// "Exchange control of A and B" (CR 701.12b); `None` for every other operation.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    let x = a.get("action")?.get("ExchangeControl")?;
    if k != "Keyword" {
        return None;
    }
    // The players who exchange are the two controllers, whoever is told to do it.
    let actor = a.get("actor").unwrap_or(&Value::Null);
    if kind(actor) != Some("One") || kind(args(actor)) != Some("AbilityController") {
        return Some(Err(shape("exchange of control actor")));
    }
    let object = |m: &str| obj_ref(x.get(m).unwrap_or(&Value::Null));
    Some(object("first").and_then(|f| Ok(Effect::ExchangeControl(f, object("second")?))))
}
