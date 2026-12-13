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
//! A payer other than the controller (the controller of a target, a target
//! player, the triggering event's player, a bound player) lowers to
//! [`Effect::PayBy`] (CR 118.12): "counter target spell unless its
//! controller pays {2}".
//!
//! Refused by name, so each is counted: a payer the player lowering does
//! not take (`shape:pay other player`), a payment that does not say whether it is
//! optional (`shape:pay mandatory`: nothing is optional unless the release
//! says so). A cost part the activation cost lowering does not take refuses
//! by its `CostPart::` kind as an activation's does.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Refusal, args, kind, shape};
use crate::json::Value;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::Effect;
use gx_ir::filter::PlayerRef;
use gx_ir::flow::Cond;
use gx_ir::pay::{Pay, PayBy};

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &[
    "Operation::PayCost",
    "Operation::PayAnyAmount",
    "PaidResource::Energy",
    "Condition::PaymentChosen",
];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "pay/5";

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// Whether the family takes an operation of kind `kind` with arguments
/// `a`. [`effect`] answers `None` for every other op, so those keep today's
/// arm; an op added here lowers through [`effect`] only.
pub fn takes(kind: &str, a: &Value) -> bool {
    kind == "PayCost" || (kind == "PayAnyAmount" && energy_any(a))
}

/// Whether `a`, a `PayAnyAmount`, is the controller's payment of energy.
fn energy_any(a: &Value) -> bool {
    let actor = field(a, "actor");
    field(a, "resource").str() == Some("Energy")
        && kind(actor) == Some("One")
        && kind(args(actor)) == Some("AbilityController")
}

/// The effect an operation of kind `kind` with arguments `a` lowers to, or
/// `None` for today's arm and refusal (`super::ability::effect` asks for
/// every op): `None` for an op the family does not [`takes`].
pub fn effect(kind: &str, a: &Value) -> Option<Result<Effect, Refusal>> {
    if !takes(kind, a) {
        return None;
    }
    if kind == "PayAnyAmount" {
        // CR 107.14, 118.12: the pick of a number, energy a unit.
        let cost = Cost {
            parts: vec![CostPart::PayEnergyAnyAmount],
        };
        return Some(Ok(Effect::Pay(Box::new(Pay { cost }))));
    }
    Some(pay(a))
}

/// One `PayCost` (CR 118.12): the payer's payment, optional or not. A
/// payer other than the ability's controller ("unless its controller
/// pays") lowers to [`Effect::PayBy`]; a payer the player lowering does not
/// take, or a set of players ("any player may pay"), keeps
/// `shape:pay other player`.
fn pay(a: &Value) -> Result<Effect, Refusal> {
    let payer = match super::kind(field(a, "player")) {
        Some("AbilityController") => None,
        _ => match super::filter::player_ref(field(a, "player")) {
            Ok(PlayerRef::You) => None,
            Ok(p) => Some(p),
            Err(_) => return Err(shape("pay other player")),
        },
    };
    // A payment that does not say it is optional is not optional (CR 118.12).
    let optional = match a.get("optional") {
        Some(Value::Bool(optional)) => *optional,
        _ => return Err(shape("pay mandatory")),
    };
    let cost = super::ability::cost(field(a, "cost"))?;
    if cost.parts.is_empty() {
        return Err(shape("pay empty cost"));
    }
    if let Some(payer) = payer {
        // Wrong lowering (scenario mutant): the controller pays instead.
        if crate::toggle::on("pay-other-player-is-you") {
            let pay = Box::new(Pay { cost });
            return Ok(if optional {
                Effect::Pay(pay)
            } else {
                Effect::PayMust(pay)
            });
        }
        return Ok(Effect::PayBy(Box::new(PayBy {
            payer,
            pay: Pay { cost },
            must: !optional,
        })));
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
