//! `gx-front::lower::pay`: the pay lowering family: "you may pay [cost]; if you do, [effect]" and "pay [cost]; if you do, [effect]" (CR 118.1, 118.12, 608.2c).
//!
//! A `PayCost` operation whose payer is the ability's controller lowers to
//! [`Effect::Pay`] when the payment is optional and [`Effect::PayMust`] when
//! it is not (CR 118.12): no yes-or-no is posed for a must, but `Cond::Paid`
//! says whether the cost could be paid. The cost is the activation cost
//! lowering's (`super::ability::cost`: mana, sacrifice, discard, life).
//! A `PaymentChosen` condition lowers to [`Cond::Paid`] with the payment's
//! number. The numbers are the instruction results the parser gives in
//! order of appearance in an ability, which is the order `gx-compile` lays
//! its payments out in.
//!
//! Refused by name, so each is counted: another player pays
//! (`shape:pay other player`), a payment that does not say whether it is
//! optional (`shape:pay mandatory`: nothing is optional unless the release
//! says so). A cost part the activation cost lowering does not take refuses
//! by its `CostPart::` kind as an activation's does.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Refusal, args, kind, shape};
use crate::json::Value;
use gx_ir::effect::Effect;
use gx_ir::flow::Cond;
use gx_ir::pay::Pay;

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &["Operation::PayCost", "Condition::PaymentChosen"];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "pay/2";

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// Whether the family takes an operation of kind `kind` with arguments
/// `a`. [`effect`] answers `None` for every other op, so those keep today's
/// arm; an op added here lowers through [`effect`] only.
pub fn takes(kind: &str, a: &Value) -> bool {
    let _ = a;
    kind == "PayCost"
}

/// The effect an operation of kind `kind` with arguments `a` lowers to, or
/// `None` for today's arm and refusal (`super::ability::effect` asks for
/// every op): `None` for an op the family does not [`takes`].
pub fn effect(kind: &str, a: &Value) -> Option<Result<Effect, Refusal>> {
    if !takes(kind, a) {
        return None;
    }
    Some(pay(a))
}

/// One `PayCost` (CR 118.12): the controller's payment, optional or not.
fn pay(a: &Value) -> Result<Effect, Refusal> {
    if super::kind(field(a, "player")) != Some("AbilityController") {
        return Err(shape("pay other player"));
    }
    // A payment that does not say it is optional is not optional (CR 118.12).
    let optional = match a.get("optional") {
        Some(Value::Bool(optional)) => *optional,
        _ => return Err(shape("pay mandatory")),
    };
    let cost = super::ability::cost(field(a, "cost"))?;
    if cost.parts.is_empty() {
        return Err(shape("pay empty cost"));
    }
    let pay = Box::new(Pay { cost });
    Ok(if optional {
        Effect::Pay(pay)
    } else {
        Effect::PayMust(pay)
    })
}

/// The condition a `Condition` `c` that no other arm takes lowers to (a payment chosen or a player who did something, CR 608.2c), or `None` for today's `Condition::` refusal (`super::flow::condition`).
pub fn cond(c: &Value) -> Option<Result<Cond, Refusal>> {
    if kind(c) != Some("PaymentChosen") {
        return None;
    }
    // A malformed number keeps today's `Condition::PaymentChosen` refusal.
    let n = args(c).int().and_then(|n| u8::try_from(n).ok())?;
    Some(Ok(Cond::Paid(n)))
}
