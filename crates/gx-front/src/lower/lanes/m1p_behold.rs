//! `gx-front::lower::lanes::m1p_behold`: the M1P-13a lane's behold lowering
//! (CR 701.4a).
//!
//! A `Behold` cost part ("behold a Dragon") of one object whose quality is a
//! creature type lowers to `CostPart::Behold` with that subtype as its filter.
//! The variant names the quality only: the engine reads both places CR
//! 701.4a names (a permanent its payer controls, a card in their hand). The
//! release spells the quality as a `CardsInHand` term; its other forms, a
//! count past one and any vocabulary word but the listed creature types keep
//! a refusal. Where a behold cost is paid is the compile path's: a resolving
//! payment (`gx-compile::routine::pay`) takes it, and so does a spell's
//! additional cost paid one way of two ("behold a Goblin or pay {2}",
//! `gx-compile::routine::m1p_addcost`); a cost to activate compiles to the
//! behold leg (forecast's reveal, `lanes::forecast`).

use super::super::{Refusal, args, kind, shape};
use super::{Answer, Hooks};
use crate::json::Value;
use gx_ir::cost::CostPart;
use gx_ir::filter::Filter;

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &[
    "CostPart::Behold",
    "CostPart::ManaAnyNumberOfTimes",
    "Operand::Term[CardsInHand/IsCreatureType]",
    "Operand::Vocabulary[CreatureType/Dragon]",
    // The release's other beheld creature types (a spell's additional cost,
    // CHUNK-m1plus-costs4).
    "Operand::Vocabulary[CreatureType/Elemental]",
    "Operand::Vocabulary[CreatureType/Elf]",
    "Operand::Vocabulary[CreatureType/Goblin]",
    "Operand::Vocabulary[CreatureType/Kithkin]",
    "Operand::Vocabulary[CreatureType/Merfolk]",
];

/// This lane's hooks: a behold cost part.
pub const HOOKS: Hooks = Hooks {
    cost_part: Some(cost_part),
    ..Hooks::NONE
};

/// `Behold` to `CostPart::Behold` (CR 701.4a), else `None`.
fn cost_part(k: &str, a: &Value) -> Answer<CostPart> {
    match k {
        "Behold" => Some(behold(a)),
        // CR 107.1c: "pay any amount of {R}", the symbols paid once per unit.
        "ManaAnyNumberOfTimes" => Some(
            crate::lower::ability::mana_cost(a).map(CostPart::ManaAnyNumberOfTimes),
        ),
        _ => None,
    }
}

/// `Behold { count 1, what: Term CardsInHand/IsCreatureType [CreatureType
/// T] }` to `CostPart::Behold(Subtype T)` (CR 701.4a, 205.3m).
fn behold(a: &Value) -> Result<CostPart, Refusal> {
    let count = a.get("count").unwrap_or(&Value::Null);
    if kind(count) != Some("Constant") || args(count).int() != Some(1) {
        return Err(shape("behold count"));
    }
    let what = a.get("what").unwrap_or(&Value::Null);
    let t = args(what);
    let term = kind(what) == Some("Term")
        && t.get("family").and_then(Value::str) == Some("CardsInHand")
        && t.get("form").and_then(Value::str) == Some("IsCreatureType");
    let [op] = t.get("operands").and_then(Value::arr).unwrap_or(&[]) else {
        return Err(shape("behold quality"));
    };
    let o = args(op);
    let name = (term
        && kind(op) == Some("Vocabulary")
        && o.get("family").and_then(Value::str) == Some("CreatureType"))
    .then(|| o.get("form").and_then(Value::str))
    .flatten()
    .ok_or_else(|| shape("behold quality"))?;
    Ok(CostPart::Behold(Filter::Subtype(
        crate::lower::filter::subtype(name).to_owned(),
    )))
}
