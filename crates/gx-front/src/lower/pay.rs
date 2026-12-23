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
use gx_ir::effect::{Effect, Recipient};
use gx_ir::filter::{ObjRef, PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::pay::{Pay, PayBy};

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &[
    "Operation::PayCost",
    "Operation::PayAnyAmount",
    "PaidResource::Energy",
    "CostPart::EnergyOneOrMore",
    "CostPart::ManaWithX",
    "Condition::PaymentChosen",
];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "pay/9";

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
    let cost = match chosen_x(field(a, "cost")).or_else(|| any_energy(field(a, "cost"))) {
        Some(cost) => cost?,
        None => super::ability::cost(field(a, "cost"))?,
    };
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
    // Wrong lowering (scenario mutant): the forage is forced, never asked.
    let forced = crate::toggle::on("pay-by-doing-forage-forced")
        && matches!(field(a, "cost").get("parts").and_then(Value::arr), Some([p]) if p.get("PlayerAction").is_some());
    Ok(if optional && !forced {
        Effect::Pay(pay)
    } else {
        Effect::PayMust(pay)
    })
}

/// "That player" after another player's payment (CR 118.12): the parser reads
/// the damage a payment's consequence deals to "that player" as the source's
/// controller, but the payer is the player the text names. After a
/// [`Effect::PayBy`] whose payer is a target or a target's controller (a
/// player the payment does not move), that recipient names the payer.
pub fn that_player(effects: &mut [Effect]) {
    let mut payer = None;
    for e in effects {
        match e {
            Effect::PayBy(x) => {
                payer = matches!(
                    x.payer,
                    PlayerRef::Target(_) | PlayerRef::ControllerOf(ObjRef::Target(_))
                )
                .then_some(x.payer);
            }
            e => {
                if let Some(p) = payer {
                    retarget(e, p);
                }
            }
        }
    }
}

/// `e` (and the arms of an `If`) with damage to the source's controller dealt to `p`.
fn retarget(e: &mut Effect, p: PlayerRef) {
    match e {
        Effect::Damage {
            to: Recipient::Players(set @ PlayerSet::One(PlayerRef::ControllerOf(ObjRef::Source))),
            ..
        } => *set = PlayerSet::One(p),
        Effect::If {
            then, otherwise, ..
        } => then
            .iter_mut()
            .chain(otherwise)
            .for_each(|e| retarget(e, p)),
        _ => {}
    }
}

/// The two energy costs whose amount the payer picks (CR 107.14, 118.12), each
/// the one cost part: "one or more {E}" (`EnergyOneOrMore`, no 0) is
/// `CostPart::PayEnergyOneOrMore`; a player action by the controller whose body
/// is the pick of any amount of energy (0 too, CR 107.1c) is
/// `CostPart::PayEnergyAnyAmount`, the cost of the bare `PayAnyAmount`
/// instruction. `None` for any other cost.
fn any_energy(c: &Value) -> Option<Result<Cost, Refusal>> {
    let [part] = c.get("parts")?.arr()? else {
        return None;
    };
    if part.str() == Some("EnergyOneOrMore") {
        return Some(Ok(Cost {
            parts: vec![CostPart::PayEnergyOneOrMore],
        }));
    }
    let act = part.get("PlayerAction")?;
    if kind(field(act, "player")) != Some("AbilityController") {
        return None;
    }
    let [ins] = field(field(act, "body"), "instructions").arr()? else {
        return None;
    };
    let op = field(args(ins), "operation");
    (kind(ins) == Some("Effect") && kind(op) == Some("PayAnyAmount") && energy_any(args(op))).then(
        || {
            Ok(Cost {
                parts: vec![CostPart::PayEnergyAnyAmount],
            })
        },
    )
}

/// Whether `v` holds a cost [`any_energy`] lowers, anywhere inside it: the census
/// then lets its `CostPart::PlayerAction` pass (`lanes::pay_by_doing::exempt`).
pub fn holds_any_energy(v: &Value) -> bool {
    match v {
        Value::Arr(xs) => xs.iter().any(holds_any_energy),
        Value::Obj(m) => any_energy(v).is_some() || m.iter().any(|(_, x)| holds_any_energy(x)),
        _ => false,
    }
}

/// The cost "{X}{R}" whose X is the payer's to pick as it is paid (CR 107.3f,
/// 118.12): one `ManaWithX` part with no defined value (`x` null), by the
/// controller. A defined X (`x` set) or a second part keeps the refusal by its
/// kind. `None` for any other cost.
fn chosen_x(c: &Value) -> Option<Result<Cost, Refusal>> {
    let [part] = c.get("parts")?.arr()? else {
        return None;
    };
    let w = part.get("ManaWithX")?;
    if !w.get("x").is_none_or(|x| matches!(x, Value::Null)) {
        return Some(Err("CostPart::ManaWithX".into()));
    }
    Some(
        super::ability::mana_cost(w.get("mana").unwrap_or(&Value::Null)).and_then(|m| {
            if m.x == 0 || !m.flex.is_empty() {
                return Err("CostPart::ManaWithX".into());
            }
            Ok(Cost {
                parts: vec![CostPart::ManaChosenX(m)],
            })
        }),
    )
}

/// The condition a `Condition` `c` that no other arm takes lowers to (a payment chosen or a player who did something, CR 608.2c), or `None` for today's `Condition::` refusal (`super::flow::condition`).
pub fn cond(c: &Value) -> Option<Result<Cond, Refusal>> {
    if kind(c) != Some("PaymentChosen") {
        return None;
    }
    // A malformed number keeps today's `Condition::PaymentChosen` refusal.
    let n = args(c).int().and_then(|n| u8::try_from(n).ok())?;
    // Wrong lowering (scenario mutant): the step after a forage follows a no too.
    if crate::toggle::on("pay-by-doing-forage-rest-unconditional") {
        use gx_ir::value::{Cmp, Value as V};
        return Some(Ok(Cond::Compare(V::Fixed(0), Cmp::Eq, V::Fixed(0))));
    }
    Some(Ok(Cond::Paid(n)))
}

#[cfg(test)]
mod chosen_x_tests {
    use super::*;
    use crate::json::parse;

    fn cost(x: &str) -> Value {
        parse(
            format!(r#"{{"parts":[{{"ManaWithX":{{"mana":["X",{{"Color":"Red"}}],"x":{x}}}}}]}}"#)
                .as_bytes(),
        )
        .expect("sample JSON parses")
    }

    /// CR 107.3f, 118.12: an X with no defined value is picked as the cost is
    /// paid; a defined value keeps the refusal by kind.
    #[test]
    fn an_undefined_x_is_chosen_as_paid_and_a_defined_one_refuses() {
        let got = chosen_x(&cost("null")).expect("a ManaWithX cost");
        assert!(matches!(
            got.expect("lowers").parts.as_slice(),
            [CostPart::ManaChosenX(_)]
        ));
        let got = chosen_x(&cost(r#"{"args":2,"kind":"Constant"}"#)).expect("a ManaWithX cost");
        assert_eq!(got.err().as_deref(), Some("CostPart::ManaWithX"));
    }
}

#[cfg(test)]
mod that_player_tests {
    use super::*;
    use gx_ir::flow::Cond;
    use gx_ir::value::Value;

    fn hit(to: PlayerRef) -> Effect {
        Effect::Damage {
            to: Recipient::Players(PlayerSet::One(to)),
            amount: Value::Fixed(5),
        }
    }

    fn after(payer: PlayerRef, to: PlayerRef) -> Vec<Effect> {
        let mut e = vec![
            Effect::PayBy(Box::new(PayBy {
                payer,
                pay: Pay {
                    cost: Cost {
                        parts: vec![CostPart::Tap],
                    },
                },
                must: false,
            })),
            Effect::If {
                cond: Cond::Not(Box::new(Cond::Paid(0))),
                then: vec![hit(to)],
                otherwise: Vec::new(),
            },
        ];
        that_player(&mut e);
        e
    }

    /// CR 118.12: "that player" after a payment by the controller of a target
    /// is that controller, where the parser named the source's controller.
    #[test]
    fn the_payer_is_that_player_after_its_payment() {
        let payer = PlayerRef::ControllerOf(ObjRef::Target(0));
        let e = after(payer, PlayerRef::ControllerOf(ObjRef::Source));
        let Effect::If { then, .. } = &e[1] else {
            panic!("{e:?}")
        };
        assert_eq!(then, &vec![hit(payer)]);
    }

    /// Other recipients, and a payer that is no target's player, are left as lowered.
    #[test]
    fn other_recipients_and_payers_stay() {
        let payer = PlayerRef::ControllerOf(ObjRef::Target(0));
        let e = after(payer, PlayerRef::You);
        let Effect::If { then, .. } = &e[1] else {
            panic!("{e:?}")
        };
        assert_eq!(then, &vec![hit(PlayerRef::You)]);
        let e = after(
            PlayerRef::EventSubject,
            PlayerRef::ControllerOf(ObjRef::Source),
        );
        let Effect::If { then, .. } = &e[1] else {
            panic!("{e:?}")
        };
        assert_eq!(then, &vec![hit(PlayerRef::ControllerOf(ObjRef::Source))]);
    }
}
