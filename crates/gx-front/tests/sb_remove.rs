//! Removing counters of one kind lowers to `Effect::RemoveCounters` (CR
//! 122.1): a fixed number, or every counter of that kind on one object. A
//! removal with no kind, a selected removal and two removals refuse by shape.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::ability;
use gx_ir::ability::Ability;
use gx_ir::arith::Expr;
use gx_ir::effect::{Counter, Effect};
use gx_ir::filter::{ObjRef, ObjSet};
use gx_ir::value::Value as Num;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).unwrap_or_else(|e| panic!("sample JSON parses: {e:?}\n{s}"))
}

/// An activated ability whose one instruction is `operation`, at no cost.
fn activation(operation: &str) -> String {
    format!(
        r#"{{"kind":"Activated","args":{{"announcement":{{"modes":null,"targets":[]}},
        "body":{{"instructions":[{{"args":{{"operation":{operation},"result":4294967295}},"kind":"Effect"}}]}},
        "cost":{{"parts":[]}},
        "limits":{{"activators":null,"condition":null,"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":false}},
        "origin":"Ordinary"}}}}"#
    )
}

fn lowered(operation: &str) -> Result<Vec<Effect>, String> {
    match ability::ability(&json(&activation(operation)))? {
        Ability::Activated { body, .. } => Ok(body.effects),
        other => panic!("not an activated ability: {other:?}"),
    }
}

/// "Remove `amount` `kind` counters from this", with `extra` removal fields.
fn remove(kind: &str, amount: &str, selection: &str) -> String {
    format!(
        r#"{{"args":{{"removals":[{{"amount":{amount},"kind":{kind},
        "player":{{"kind":"AbilityController"}},
        "recipients":{{"args":{{"args":{{"kind":"Source"}},"kind":"One"}},"kind":"Objects"}},
        "selection":{selection}}}]}},"kind":"RemoveCounters"}}"#
    )
}

const ONE: &str = r#"{"Count":{"Exactly":{"args":1,"kind":"Constant"}}}"#;

#[test]
fn a_fixed_removal_of_one_kind_lowers() {
    let effects = lowered(&remove(r#"{"PowerToughness":[-1,-1]}"#, ONE, "null")).expect("lowers");
    assert_eq!(
        effects,
        vec![Effect::RemoveCounters(
            ObjSet::One(ObjRef::Source),
            Counter::MinusOne,
            Num::Fixed(1)
        )]
    );
}

#[test]
fn removing_all_of_a_kind_counts_them() {
    let effects =
        lowered(&remove(r#"{"Named":"ChargeCounter"}"#, r#""All""#, "null")).expect("lowers");
    assert_eq!(
        effects,
        vec![Effect::RemoveCounters(
            ObjSet::One(ObjRef::Source),
            Counter::Charge,
            Num::Expr(Box::new(Expr::CountersOn(
                Some(Counter::Charge),
                ObjRef::Source
            )))
        )]
    );
}

#[test]
fn other_removals_refuse_by_shape() {
    // CR 608.2d: one counter of no named kind is of a kind its controller picks; several are not built.
    let one = lowered(&remove("null", ONE, "null")).expect("lowers");
    let picked = gx_ir::effect::PickedCounter {
        on: gx_ir::effect::CounterHolder::Object(ObjRef::Source),
        act: gx_ir::effect::CounterAct::Remove,
    };
    assert_eq!(one, vec![Effect::PickedCounter(picked)]);
    let two = ONE.replace(r#""args":1"#, r#""args":2"#);
    assert_ne!(two, ONE);
    let any = lowered(&remove("null", &two, "null")).expect_err("refused");
    assert_eq!(any, "shape:counter removal kind");
}

/// CR 608.2d: counters off "one of" or "any number of" objects come off what was picked just before.
#[test]
fn a_removal_from_picked_objects_is_a_pick_and_a_removal() {
    let sel = r#"{"count":"AnyNumber","player":{"kind":"AbilityController"}}"#;
    let all = r#"{"args":{"filter":{"args":"Creature","kind":"CardType"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}"#;
    let op = remove(r#"{"Named":"ChargeCounter"}"#, ONE, sel);
    let source = r#"{"args":{"kind":"Source"},"kind":"One"}"#;
    assert!(op.contains(source), "{op}");
    let effects = lowered(&op.replace(source, all)).expect("lowers");
    let [Effect::Pick(_), Effect::RemoveCounters(ObjSet::Moved(_), Counter::Charge, Num::Fixed(1))] =
        &effects[..]
    else {
        panic!("{effects:?}");
    };
}

/// CR 122.1: a player loses every counter, or every one of a kind that players have.
#[test]
fn players_lose_all_their_counters() {
    use gx_ir::filter::{PlayerRef, PlayerSet};
    let lost = |kind: &str, amount: &str| {
        lowered(&format!(
            r#"{{"args":{{"removals":[{{"amount":{amount},"kind":{kind},"player":{{"kind":"AbilityController"}},
            "recipients":{{"args":{{"args":{{"kind":"AbilityController"}},"kind":"OpponentsOf"}},"kind":"Players"}},
            "selection":null}}]}},"kind":"RemoveCounters"}}"#
        ))
    };
    let them = PlayerSet::Opponents(PlayerRef::You);
    for (kind, k) in [("null", Counter::EachKind), (r#"{"Named":"RadCounter"}"#, Counter::Rad)] {
        assert_eq!(lost(kind, r#""All""#), Ok(vec![Effect::LosePlayerCounters(them, k)]));
    }
    let charge = lost(r#"{"Named":"ChargeCounter"}"#, r#""All""#);
    assert_eq!(charge, Err("shape:counter removal recipients".into()));
    assert_eq!(lost("null", ONE), Err("shape:counter removal amount".into()));
}

/// CR 122.1: "remove all gold counters from all creatures" is one instruction
/// over the set; with no kind named it still refuses.
#[test]
fn removing_all_of_a_kind_from_a_set_is_one_instruction() {
    let all = r#"{"args":{"filter":{"args":"Creature","kind":"CardType"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}"#;
    let from_all = |kind: &str| {
        format!(
            r#"{{"args":{{"removals":[{{"amount":"All","kind":{kind},
            "player":{{"kind":"AbilityController"}},
            "recipients":{{"args":{all},"kind":"Objects"}},
            "selection":null}}]}},"kind":"RemoveCounters"}}"#
        )
    };
    let effects = lowered(&from_all(r#"{"Named":"ChargeCounter"}"#)).expect("lowers");
    let [Effect::CountersWhole(on, counter, remove)] = &effects[..] else {
        panic!("{effects:?}");
    };
    assert!(matches!(on, ObjSet::Zone { .. }), "{on:?}");
    assert_eq!((*counter, *remove), (Counter::Charge, true));
    // No kind named with "all": every kind it holds goes (CR 122.1).
    let effects = lowered(&from_all("null")).expect("lowers");
    let [Effect::CountersWhole(on, counter, remove)] = &effects[..] else {
        panic!("{effects:?}");
    };
    assert!(matches!(on, ObjSet::Zone { .. }), "{on:?}");
    assert_eq!((*counter, *remove), (Counter::EachKind, true));
}

/// One object with no kind and "all" is the same whole removal; a fixed number
/// of no kind is a pick ([`other_removals_refuse_by_shape`]).
#[test]
fn removing_all_of_every_kind_from_one_object() {
    let effects = lowered(&remove("null", r#""All""#, "null")).expect("lowers");
    assert_eq!(
        effects,
        vec![Effect::CountersWhole(ObjSet::One(ObjRef::Source), Counter::EachKind, true)]
    );
}

/// CR 122.1, 107.1: "remove up to two counters" and "any number" are picked as it resolves, of the kind named
/// or of any; "up to" is one number for all kinds together.
#[test]
fn a_removal_of_up_to_a_number_is_picked() {
    let two = r#"{"Count":{"UpTo":{"args":2,"kind":"Constant"}}}"#;
    let any = r#"{"Count":"AnyNumber"}"#;
    for (amount, most) in [(two, Some(gx_ir::value::Value::Fixed(2))), (any, None)] {
        for (kind, want) in [("null", None), (r#"{"Named":"ChargeCounter"}"#, Some(Counter::Charge))] {
            let effects = lowered(&remove(kind, amount, "null")).expect("lowers");
            let [Effect::PickedCounters(x)] = &effects[..] else {
                panic!("{effects:?}");
            };
            assert_eq!((x.kind, &x.most, &x.to), (want, &most, &None));
        }
    }
}
