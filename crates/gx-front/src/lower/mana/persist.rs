//! `gx-front::lower::mana::persist`: mana that does not empty as steps end (CR 106.4, 500.5,
//! 611.2a). An `AddMana` whose only restriction is the parser's `Persists(duration)` lowers as its
//! unrestricted production wrapped in `Effect::AddManaPersists`; the production is lowered by
//! `super::made`, so a fixed, chosen or counted one is whatever it lowers to unwrapped.
//!
//! Design: [03-events-journal.md](../../../../../docs/hld/03-events-journal.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::super::shape;
use super::Refusal;
use crate::json::Value;
use gx_ir::continuous::Duration;
use gx_ir::effect::Effect;

/// The lowering of the `AddMana` arguments `a` when their restriction is exactly `Persists`, else
/// `None`. Only "until end of turn" and "until end of combat" lower; another duration refuses
/// `shape:mana persists duration`.
pub(super) fn lower(a: &Value) -> Option<Result<Effect, Refusal>> {
    let d = a.get("restriction")?.get("Persists")?;
    if a.get("restriction")?.obj()?.len() != 1 {
        return None;
    }
    let until = match d.str() {
        Some("EndOfTurn") => Duration::EndOfTurn,
        Some("EndOfCombat") => Duration::EndOfCombat,
        _ => return Some(Err(shape("mana persists duration"))),
    };
    Some(super::made(&unrestricted(a)?).map(|e| Effect::AddManaPersists(Box::new(e), until)))
}

/// The `AddMana` arguments `a` without their restriction.
pub(super) fn unrestricted(a: &Value) -> Option<Value> {
    let Value::Obj(fields) = a else { return None };
    let plain = fields.iter().map(|(k, v)| match k.as_str() {
        "restriction" => (k.clone(), Value::Null),
        _ => (k.clone(), v.clone()),
    });
    Some(Value::Obj(plain.collect()))
}
