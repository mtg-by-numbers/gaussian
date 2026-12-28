//! Impending (CR 702.176a): "Impending N—[cost]" represents four abilities:
//! an alternative cost (`Casting::AlternativeCost`, lowered by
//! `lower::casting::alternative`), an entry replacement that adds N time
//! counters if the impending cost was paid (`Value::When(Cond::AltCostPaid, N)`),
//! a static ability removing the creature card type while the impending cost
//! was paid and it has a time counter (`StaticCond::AltCostPaid(SourceMatches)`),
//! and an end-step trigger with an intervening "if" on both conditions that
//! removes a time counter (CR 603.4).

use super::super::{Refusal, args, kind, null};
use crate::json::Value;
use crate::lower::counter::counter_id;
use gx_ir::ability::{Ability, Step, TriggerEvent};
use gx_ir::casting::AltCost;
use gx_ir::cda::{Cda, CdaChange};
use gx_ir::change::Change;
use gx_ir::effect::{Body, Counter, Effect};
use gx_ir::enter::Entry;
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::statics::{Scope, StaticAbility, StaticCond};
use gx_ir::value::{Cmp, Value as Num};

/// The mechanic name this module lowers.
pub const NAME: &str = "Impending";

/// The abilities a printed impending ability `a` lowers to, or `None` when `a`
/// is not one. A cost the alternative-cost family refuses, a non-constant or
/// non-positive amount, or a non-null filter refuses `engine:mechanic Impending`
/// or that family's name.
pub fn abilities(a: &Value) -> Option<Result<Vec<Ability>, Refusal>> {
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        a = args(a).get("ability")?;
    }
    let x = args(a);
    if kind(a) != Some("Mechanic") || x.get("mechanic").and_then(Value::str) != Some(NAME) {
        return None;
    }
    let refused = || Some(Err(format!("engine:mechanic {NAME}")));
    if !null(x.get("filter")) {
        return refused();
    }
    let Some(cost) = x.get("cost").filter(|c| !c.is_null()) else {
        return refused();
    };
    let Some(n) = x
        .get("amount")
        .filter(|v| kind(v) == Some("Constant"))
        .and_then(|v| args(v).int())
        .and_then(|v| u8::try_from(v).ok())
        .filter(|&v| v > 0)
    else {
        return refused();
    };
    Some(crate::lower::casting::alternative(cost).map(|c| {
        let time = Counter::Time;
        let has_time = Filter::Counters {
            kind: counter_id(time),
            cmp: Cmp::Ge,
            value: Num::Fixed(1),
        };
        let enter = Entry {
            counters: vec![(
                time,
                Num::When(
                    Box::new(Cond::AltCostPaid(AltCost::Impending)),
                    Box::new(Num::Fixed(i32::from(n))),
                ),
            )],
            ..Entry::default()
        };
        let not_creature = StaticAbility {
            scope: Scope::This,
            changes: vec![Change::Cda(Box::new(Cda {
                change: CdaChange::RemoveTypes(vec![CardType::Creature]),
                cda: false,
            }))],
            cond: Some(StaticCond::AltCostPaid(
                AltCost::Impending,
                Box::new(StaticCond::SourceMatches(Box::new(has_time.clone()))),
            )),
        };
        let remove = Ability::Triggered {
            event: TriggerEvent::Step {
                step: Step::End,
                players: PlayerSet::One(PlayerRef::You),
            },
            body: Body {
                targets: Vec::new(),
                effects: vec![
                    Effect::Intervening(Cond::All(vec![
                        Cond::AltCostPaid(AltCost::Impending),
                        Cond::Is(ObjRef::Source, has_time),
                    ])),
                    Effect::RemoveCounters(ObjSet::One(ObjRef::Source), time, Num::Fixed(1)),
                ],
                ..Default::default()
            },
        };
        vec![
            Ability::Casting(Box::new(c)),
            Ability::Enter(Box::new(enter)),
            Ability::Static(not_creature),
            remove,
        ]
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mech(amount: &str, cost: &str, filter: &str) -> Value {
        let src = format!(
            r#"{{"args":{{"amount":{amount},"cost":{cost},"filter":{filter},"mechanic":"Impending"}},"kind":"Mechanic"}}"#
        );
        crate::json::parse(src.as_bytes()).expect("sample parses")
    }

    const COST: &str = r#"{"parts":[{"Mana":[{"Generic":1},{"Color":"Black"}]}]}"#;
    const FIVE: &str = r#"{"args":5,"kind":"Constant"}"#;

    #[test]
    fn impending_lowers_to_four_abilities() {
        let a = abilities(&mech(FIVE, COST, "null")).unwrap().unwrap();
        assert_eq!(a.len(), 4);
        assert!(matches!(a[0], Ability::Casting(_)));
        assert!(matches!(a[1], Ability::Enter(_)));
        assert!(matches!(a[2], Ability::Static(_)));
        assert!(matches!(a[3], Ability::Triggered { .. }));
    }

    #[test]
    fn malformed_impending_is_refused() {
        assert_eq!(
            abilities(&mech("null", COST, "null")),
            Some(Err("engine:mechanic Impending".to_owned()))
        );
        assert_eq!(
            abilities(&mech(FIVE, "null", "null")),
            Some(Err("engine:mechanic Impending".to_owned()))
        );
        assert_eq!(
            abilities(&mech(FIVE, COST, r#"{"kind":"Any"}"#)),
            Some(Err("engine:mechanic Impending".to_owned()))
        );
    }
}
