//! The number of counters on one object lowers to `Expr::CountersOn` (CR
//! 122.1, 608.2h), and doubling the counters of one kind on one object to an
//! `AddCounters` of that many (CR 701.10e). A count over a set and a
//! doubling of every kind refuse by shape.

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

/// The source as an object set.
const SOURCE: &str = r#"{"args":{"kind":"Source"},"kind":"One"}"#;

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

/// "Gain life equal to the number of `kind` counters on `objects`".
fn gain(kind: &str, objects: &str) -> String {
    format!(
        r#"{{"args":{{"amount":{{"args":{{"information":"CurrentOrLastKnown","kind":{kind},
        "recipients":{{"args":{objects},"kind":"Objects"}}}},"kind":"CountCounters"}},
        "players":{{"args":{{"kind":"AbilityController"}},"kind":"One"}}}},"kind":"GainLife"}}"#
    )
}

/// CR 122.1: a count of one kind, or of every kind, on the source.
#[test]
fn a_count_of_counters_on_one_object_lowers() {
    for (kind, want) in [
        (r#"{"PowerToughness":[1,1]}"#, Some(Counter::PlusOne)),
        (r#"{"Named":"ChargeCounter"}"#, Some(Counter::Charge)),
        ("null", None),
    ] {
        let effects = lowered(&gain(kind, SOURCE)).expect("lowers");
        let [Effect::GainLife(_, Num::Expr(e))] = effects.as_slice() else {
            panic!("{kind}: {effects:?}");
        };
        assert_eq!(**e, Expr::CountersOn(want, ObjRef::Source), "{kind}");
    }
}

/// CR 122.1: a count over every creature is the sum over the set.
#[test]
fn a_count_over_a_set_is_the_sum_over_its_objects() {
    let all = r#"{"args":{"filter":{"args":"Creature","kind":"CardType"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}"#;
    let effects = lowered(&gain(r#"{"PowerToughness":[1,1]}"#, all)).expect("lowers");
    let [Effect::GainLife(_, Num::Expr(e))] = effects.as_slice() else {
        panic!("{effects:?}");
    };
    assert!(
        matches!(
            &**e,
            Expr::CountersIn(Some(Counter::PlusOne), ObjSet::Zone { .. })
        ),
        "{e:?}"
    );
}

/// CR 709.5: the Rooms that have an unlocked door, as the card data counts them, are the unlocked doors of the
/// Rooms; a count of the Rooms themselves stays one.
#[test]
fn unlocked_doors_are_counted_and_not_their_rooms() {
    let rooms = r#"{"args":{"filter":{"args":"Room","kind":"Subtype"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}"#;
    let doors = format!(
        r#"{{"args":{{"filter":{{"args":"UnlockedDoor","kind":"State"}},"objects":{rooms}}},"kind":"Matching"}}"#
    );
    let count = |set: &str| {
        let gain = format!(
            r#"{{"args":{{"amount":{{"args":{set},"kind":"CountObjects"}},"players":{{"args":{{"kind":"AbilityController"}},"kind":"One"}}}},"kind":"GainLife"}}"#
        );
        match lowered(&gain).expect("lowers").as_slice() {
            [Effect::GainLife(_, n)] => n.clone(),
            other => panic!("{other:?}"),
        }
    };
    let Num::Expr(e) = count(&doors) else {
        panic!("a number of doors");
    };
    assert!(matches!(&*e, Expr::DoorsOf(ObjSet::Zone { .. })), "{e:?}");
    assert!(matches!(count(rooms), Num::Count(_)));
}

/// CR 701.10e: doubling one kind on the source puts as many again; doubling
/// every kind refuses.
#[test]
fn doubling_one_kind_adds_as_many() {
    let double = |kind: &str| {
        format!(r#"{{"args":{{"kind":{kind},"objects":{SOURCE}}},"kind":"DoubleCounters"}}"#)
    };
    let effects = lowered(&double(r#"{"PowerToughness":[1,1]}"#)).expect("lowers");
    assert_eq!(
        effects,
        vec![Effect::AddCounters {
            on: ObjSet::One(ObjRef::Source),
            counter: Counter::PlusOne,
            count: Num::Expr(Box::new(Expr::CountersOn(
                Some(Counter::PlusOne),
                ObjRef::Source
            ))),
        }]
    );
    assert_eq!(
        lowered(&double("null")).expect("lowers"),
        vec![Effect::CountersWhole(
            ObjSet::One(ObjRef::Source),
            Counter::EachKind,
            false
        )]
    );
}

/// CR 701.10e: doubling one kind on each creature is one instruction over the
/// set, each object counting its own; every kind at once is `Counter::EachKind`.
#[test]
fn doubling_one_kind_on_each_of_a_set_is_one_instruction() {
    let all = r#"{"args":{"filter":{"args":"Creature","kind":"CardType"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}"#;
    let double = |kind: &str| {
        format!(r#"{{"args":{{"kind":{kind},"objects":{all}}},"kind":"DoubleCounters"}}"#)
    };
    let effects = lowered(&double(r#"{"PowerToughness":[1,1]}"#)).expect("lowers");
    let [Effect::CountersWhole(on, counter, remove)] = &effects[..] else {
        panic!("{effects:?}");
    };
    assert!(matches!(on, ObjSet::Zone { .. }), "{on:?}");
    assert_eq!((*counter, *remove), (Counter::PlusOne, false));
    let effects = lowered(&double("null")).expect("lowers");
    assert!(
        matches!(
            &effects[..],
            [Effect::CountersWhole(
                ObjSet::Zone { .. },
                Counter::EachKind,
                false
            )]
        ),
        "{effects:?}"
    );
}
