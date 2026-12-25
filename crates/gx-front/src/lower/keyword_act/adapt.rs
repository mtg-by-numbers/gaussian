//! `gx-front::lower::keyword_act::adapt`: `KeywordAction::Adapt` (CR 701.46a)
//! and `KeywordAction::Bolster` (CR 701.39a), each from the effects a card's
//! text could spell out.
//!
//! | Instruction | Lowers to |
//! |---|---|
//! | `Keyword { Adapt { amount: N }, actor: you }` | `If` the source has no +1/+1 counter (`Expr::CountersOn`, read as the ability resolves), `AddCounters` of N on it |
//! | `Keyword { Bolster { amount: N }, actor: you }` | `KeywordAct::CountersOnChosen` of N +1/+1 counters among the creatures you control whose toughness is the least among them (`Expr::Least`) |
//!
//! An ability that adapts can be activated whatever counters the permanent has;
//! only the resolution looks (CR 701.46a). An actor other than the ability's
//! controller, or a named subject, refuses `shape:adapt` or `shape:bolster`.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::{field, is_you};
use crate::json::Value;
use crate::lower::filter::number;
use crate::lower::{Refusal, shape};
use crate::toggle::on;
use gx_ir::arith::Expr;
use gx_ir::effect::{Counter, Effect, KeywordAct};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, Prop, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value as Num};

/// Either action, or `None` for any other.
pub(super) fn action(a: &Value, act: &Value) -> Option<Result<Vec<Effect>, Refusal>> {
    if let Some(x) = act.get("Adapt") {
        return Some(adapt(field(a, "actor"), x));
    }
    act.get("Bolster").map(|x| bolster(field(a, "actor"), x))
}

/// "Adapt N" (CR 701.46a).
fn adapt(actor: &Value, x: &Value) -> Result<Vec<Effect>, Refusal> {
    let named = !matches!(x.get("subject"), None | Some(Value::Null));
    if crate::lower::statics::check_keys(x, &["amount", "subject"]).is_err()
        || named
        || !is_you(actor)
    {
        return Err(shape("adapt"));
    }
    let put = Effect::AddCounters {
        on: ObjSet::One(ObjRef::Source),
        counter: Counter::PlusOne,
        count: number(field(x, "amount"))?,
    };
    // Mutant: the counters it has are not looked at.
    if on("adapt-always-puts-counters") {
        return Ok(vec![put]);
    }
    // Mutant: a counter of any kind stops it.
    let kind = (!on("adapt-stopped-by-any-counter")).then_some(Counter::PlusOne);
    let has = Num::Expr(Box::new(Expr::CountersOn(kind, ObjRef::Source)));
    Ok(vec![Effect::If {
        cond: Cond::Compare(has, Cmp::Eq, Num::Fixed(0)),
        then: vec![put],
        otherwise: Vec::new(),
    }])
}

/// "Bolster N" (CR 701.39a): the pick is made as the action happens and is no target.
fn bolster(actor: &Value, x: &Value) -> Result<Vec<Effect>, Refusal> {
    if crate::lower::statics::check_keys(x, &["amount"]).is_err() || !is_you(actor) {
        return Err(shape("bolster"));
    }
    let n = number(field(x, "amount"))?;
    let creature = Filter::Type(CardType::Creature);
    let yours = Filter::Controller(Relation::You);
    let zone = |filter| ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    };
    // Mutant: the least toughness is looked for among every player's creatures.
    let among = if on("bolster-least-of-all-creatures") {
        creature.clone()
    } else {
        Filter::AllOf(vec![creature.clone(), yours.clone()])
    };
    // Mutant: the least power decides.
    let by = if on("bolster-by-power") {
        Prop::Power
    } else {
        Prop::Toughness
    };
    let mut parts = vec![creature, yours];
    // Mutant: any creature you control may be chosen.
    if !on("bolster-any-creature") {
        let least = Num::Expr(Box::new(Expr::Least(by, zone(among))));
        parts.push(Filter::Compare(by, Cmp::Eq, least));
    }
    Ok(vec![Effect::KeywordAct(Box::new(
        KeywordAct::CountersOnChosen {
            set: zone(Filter::AllOf(parts)),
            counter: Counter::PlusOne,
            n,
        },
    ))])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lowered(act: &str, actor: &str) -> Option<Result<Vec<Effect>, Refusal>> {
        let v = crate::json::parse(
            format!(
                r#"{{"action":{{{act}}},"actor":{{"args":{{"kind":"{actor}"}},"kind":"One"}}}}"#
            )
            .as_bytes(),
        )
        .expect("json");
        action(&v, field(&v, "action"))
    }

    const ADAPT: &str = r#""Adapt":{"amount":{"args":3,"kind":"Constant"},"subject":null}"#;
    const BOLSTER: &str = r#""Bolster":{"amount":{"args":3,"kind":"Constant"}}"#;

    /// CR 701.46a: the counters are put only if there is none of that kind.
    #[test]
    fn adapt_is_a_test_then_the_counters() {
        let v = lowered(ADAPT, "AbilityController")
            .expect("an action")
            .expect("lowers");
        let [Effect::If { cond, then, .. }] = v.as_slice() else {
            panic!("one test: {v:?}");
        };
        let none = Num::Expr(Box::new(Expr::CountersOn(
            Some(Counter::PlusOne),
            ObjRef::Source,
        )));
        assert_eq!(*cond, Cond::Compare(none, Cmp::Eq, Num::Fixed(0)));
        assert!(matches!(
            then.as_slice(),
            [Effect::AddCounters {
                on: ObjSet::One(ObjRef::Source),
                count: Num::Fixed(3),
                ..
            }]
        ));
    }

    /// CR 701.39a: one of the creatures you control tied for the least toughness.
    #[test]
    fn bolster_chooses_among_the_least_tough() {
        let v = lowered(BOLSTER, "AbilityController")
            .expect("an action")
            .expect("lowers");
        let [Effect::KeywordAct(k)] = v.as_slice() else {
            panic!("one action: {v:?}");
        };
        let KeywordAct::CountersOnChosen {
            set:
                ObjSet::Zone {
                    filter: Filter::AllOf(f),
                    ..
                },
            counter: Counter::PlusOne,
            n: Num::Fixed(3),
        } = &**k
        else {
            panic!("a choice: {k:?}");
        };
        assert!(matches!(
            f.last(),
            Some(Filter::Compare(Prop::Toughness, Cmp::Eq, _))
        ));
    }

    /// Another player as the actor is refused by name; another action is not this file's.
    #[test]
    fn another_actor_refuses() {
        assert_eq!(lowered(ADAPT, "EventPlayer"), Some(Err(shape("adapt"))));
        assert_eq!(lowered(BOLSTER, "EventPlayer"), Some(Err(shape("bolster"))));
        assert_eq!(lowered(r#""Amass":{}"#, "AbilityController"), None);
    }
}
