//! Scavenge (`gx_front::lower::mech::kw3::scavenge`; CR 702.97a): "Scavenge
//! [cost]" lowers to a graveyard-scoped activated ability with sorcery timing,
//! cost mana plus exile self, one creature target, and +1/+1 counters equal to
//! the source card's power as it last existed in the graveyard (CR 608.2h).
//! A cost with `{X}` or a non-mana part, or a filter or amount, refuses by the
//! mechanic's name.

gx_alloc::install!();

use gx_front::ir::ability::{Ability, Limits};
use gx_front::ir::arith::Expr;
use gx_front::ir::cost::CostPart;
use gx_front::ir::effect::{Counter, Destination, Effect, Players, TargetKind};
use gx_front::ir::filter::{CardType, Filter, ObjRef, ObjSet, Prop, Zone};
use gx_front::ir::scoped::{ScopeZone, Scoped};
use gx_front::ir::value::Value as Num;
use gx_front::json::{Value, parse};
use gx_front::lower::mech;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// A scavenge node whose cost has the given parts.
fn node(parts: &str) -> Value {
    json(&format!(
        r#"{{"kind":"WithPresentation","args":{{"label":null,"reminder":true,"ability":
            {{"kind":"Mechanic","args":{{"amount":null,"cost":{{"parts":[{parts}]}},
            "filter":null,"mechanic":"Scavenge"}}}}}}}}"#
    ))
}

/// CR 702.97a, 608.2h: scavenge {2}{B} lowers to a graveyard-scoped sorcery
/// ability that exiles the source as a cost and puts +1/+1 counters equal to
/// its power on target creature.
#[test]
fn scavenge_lowers_to_graveyard_exile_self_power_counters() {
    let a = mech::ability(&node(r#"{"Mana":[{"Generic":2},{"Color":"Black"}]}"#))
        .expect("a mechanic")
        .expect("lowers");
    let Ability::Scoped(scoped) = a else {
        panic!("expected Ability::Scoped, got {a:?}");
    };
    let Scoped {
        zone,
        cycling,
        reinforce,
        ability,
    } = *scoped;
    assert_eq!(zone, ScopeZone::Graveyard);
    assert!(!cycling);
    assert!(!reinforce);
    let Ability::Activated { cost, limits, body } = ability else {
        panic!("expected Ability::Activated, got {ability:?}");
    };
    assert_eq!(
        limits,
        Limits {
            sorcery: true,
            ..Limits::default()
        }
    );
    let [CostPart::Mana(m), CostPart::Move { set, count, to }] = cost.parts.as_slice() else {
        panic!("expected mana + exile self cost, got {:?}", cost.parts);
    };
    assert_eq!(m.generic, 2);
    assert_eq!(m.x, 0);
    assert_eq!(m.pips.iter().map(|&p| u32::from(p)).sum::<u32>(), 1);
    assert_eq!(*set, ObjSet::One(ObjRef::Source));
    assert_eq!(*count, 1);
    assert_eq!(*to, Destination::Exile);

    let [target] = body.targets.as_slice() else {
        panic!("expected one target, got {:?}", body.targets);
    };
    assert_eq!(target.kind, TargetKind::Object(Zone::Battlefield));
    assert_eq!(target.filter, Filter::Type(CardType::Creature));
    assert_eq!(target.players, Players::All);

    assert_eq!(
        body.effects,
        vec![Effect::AddCounters {
            on: ObjSet::One(ObjRef::Target(0)),
            counter: Counter::PlusOne,
            count: Num::Expr(Box::new(Expr::Of(Prop::Power, ObjRef::Source))),
        }]
    );
    assert!(
        mech::missing(&["Mechanic::Scavenge".to_owned()].into_iter().collect())
            .next()
            .is_none(),
        "scavenge is a lowered mechanic"
    );
}

/// CR 702.97a: scavenge {0} lowers with zero mana cost.
#[test]
fn scavenge_zero_mana_cost_lowers() {
    let a = mech::ability(&node(r#"{"Mana":[{"Generic":0}]}"#))
        .expect("a mechanic")
        .expect("lowers");
    let Ability::Scoped(scoped) = a else {
        panic!("expected Ability::Scoped, got {a:?}");
    };
    let Ability::Activated { cost, .. } = scoped.ability else {
        panic!("expected Ability::Activated");
    };
    let [CostPart::Mana(m), CostPart::Move { .. }] = cost.parts.as_slice() else {
        panic!("expected mana + move");
    };
    assert_eq!(m.generic, 0);
    assert_eq!(m.pips, [0; 6]);
}

/// A scavenge cost with a non-mana part or `{X}` refuses by the mechanic's name.
#[test]
fn scavenge_with_invalid_cost_refuses_by_name() {
    let r =
        mech::ability(&node(r#"{"Mana":[{"Color":"Black"}]},{"Tap":null}"#)).expect("a mechanic");
    assert_eq!(r.err().as_deref(), Some("engine:mechanic Scavenge"));
    let r = mech::ability(&node(r#"{"Mana":["X",{"Color":"Green"}]}"#)).expect("a mechanic");
    assert_eq!(r.err().as_deref(), Some("engine:mechanic Scavenge"));
}
