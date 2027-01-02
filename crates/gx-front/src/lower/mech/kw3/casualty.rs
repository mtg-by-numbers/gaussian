//! Casualty N (CR 702.153a): an optional additional cost to cast the spell, a
//! sacrifice of one creature with power N or more, and a trigger of the spell
//! itself when it is cast that copies it if the cost was paid. One printed
//! ability is two: the cost, in the kicker family's shape (`Casting::KickerCost`,
//! whose bits the trigger reads back as `Cond::Kicked`), and the cast trigger.
//! Each instance is its own pair (CR 702.153b). A face that prints a kicker
//! beside it shares those bits and refuses `engine:mechanic Casualty`. The
//! wrong compiles (`cr_keywords_3`) accept any creature, or never copy.

use crate::json::Value;
use crate::lower::{Refusal, args, kind, null};
use crate::toggle;
use gx_ir::ability::Ability;
use gx_ir::casting::Casting;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::filter::{CardType, Filter, ObjSet, Prop, Zone};
use gx_ir::value::{Cmp, Value as Num};

/// The abilities a printed casualty ability `a` lowers to, or `None` when `a`
/// is not one.
pub fn abilities(a: &Value) -> Option<Result<Vec<Ability>, Refusal>> {
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        a = args(a).get("ability")?;
    }
    let x = args(a);
    if kind(a) != Some("Mechanic") || x.get("mechanic").and_then(Value::str) != Some("Casualty") {
        return None;
    }
    let n = x
        .get("amount")
        .filter(|v| kind(v) == Some("Constant"))
        .and_then(|v| args(v).int())
        .and_then(|v| i32::try_from(v).ok())
        .filter(|&v| v > 0);
    Some(match n {
        Some(n) if null(x.get("cost")) && null(x.get("filter")) => Ok(casualty(n)),
        _ => Err("engine:mechanic Casualty".to_owned()),
    })
}

/// The cost record and the cast trigger of casualty `n`.
fn casualty(n: i32) -> Vec<Ability> {
    let creature = Filter::Type(CardType::Creature);
    let filter = if toggle::on("casualty-any-creature") {
        creature
    } else {
        Filter::AllOf(vec![
            creature,
            Filter::Compare(Prop::Power, Cmp::Ge, Num::Fixed(n)),
        ])
    };
    let cost = Cost {
        parts: vec![CostPart::Sacrifice {
            set: ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter,
            },
            count: 1,
        }],
    };
    vec![
        Ability::Casting(Box::new(Casting::KickerCost(Box::new(cost)))),
        super::copy_on_cast(Num::Fixed(1), !toggle::on("casualty-never-copies")),
    ]
}
