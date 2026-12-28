//! Lowering of `CountDistinct` (the number of different powers, basic land
//! types, card types or colours among objects: CR 208.1, 305.6, 205.2a,
//! 105.2) onto `Expr::Distinct`, through the shared number path into a flow
//! condition; the other properties keep their refusal by kind (#4251).
//! Invented JSON in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::fields;
use gx_front::ir::arith::{DistinctProp, Expr};
use gx_front::ir::filter::ObjSet;
use gx_front::ir::flow::Cond;
use gx_front::ir::value::{Cmp, Value as Num};
use gx_front::json::{Value, parse};
use gx_front::lower::{filter, flow};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

const SET: &str = r#"{"kind":"Zone","args":{"filter":{"kind":"CardType","args":"Creature"},"kind":"Permanent","scope":{"Shared":"Battlefield"}}}"#;

fn distinct(property: &str) -> Value {
    json(&format!(
        r#"{{"kind":"CountDistinct","args":{{"objects":{SET},"property":"{property}"}}}}"#
    ))
}

/// Each supported property lowers to its `Expr::Distinct`, reading every field.
#[test]
fn each_property_lowers_to_a_distinct_count() {
    let cases = [
        ("Powers", DistinctProp::Powers),
        ("BasicLandTypes", DistinctProp::BasicLandTypes),
        ("CardTypes", DistinctProp::CardTypes),
        ("Colors", DistinctProp::Colours),
        ("Names", DistinctProp::Names),
    ];
    let want_set = filter::set(&json(SET)).expect("the set lowers");
    for (name, p) in cases {
        let v = distinct(name);
        let (res, ledger) = fields::armed(&v, || filter::number(&v));
        assert_eq!(
            res.expect("distinct lowers"),
            Num::Expr(Box::new(Expr::Distinct(want_set.clone(), p))),
            "{name}"
        );
        assert!(ledger.unread(&v).is_empty(), "unread: {:?}", ledger.unread(&v));
    }
    assert!(matches!(want_set, ObjSet::Zone { .. }));
}

/// "Three or more different powers" in a flow condition reaches the shared
/// number path.
#[test]
fn a_comparison_of_the_count_lowers_in_a_condition() {
    let c = json(&format!(
        r#"{{"kind":"Compare","args":{{"left":{},"test":{{"kind":"Compare","args":{{"comparison":"GreaterOrEqual","value":{{"kind":"Constant","args":3}}}}}}}}}}"#,
        r#"{"kind":"CountDistinct","args":{"objects":"#.to_owned() + SET + r#","property":"Powers"}}"#
    ));
    let want_set = filter::set(&json(SET)).expect("the set lowers");
    assert_eq!(
        flow::condition(&c).expect("condition lowers"),
        Cond::Compare(
            Num::Expr(Box::new(Expr::Distinct(want_set, DistinctProp::Powers))),
            Cmp::Ge,
            Num::Fixed(3)
        )
    );
}

/// Controllers and owners are no property counted here: they refuse by the `Expr::` kind.
#[test]
fn other_properties_refuse_by_kind() {
    for p in ["Controllers", "Owners"] {
        assert_eq!(
            filter::number(&distinct(p)).unwrap_err(),
            "Expr::CountDistinct",
            "{p}"
        );
    }
}

/// CR 202.3, 205.3j, 205.3m: mana values, creature types and planeswalker types are counted like
/// the other properties.
#[test]
fn mana_values_and_creature_types_are_counted() {
    for (name, p) in [
        ("ManaValues", DistinctProp::ManaValues),
        ("CreatureTypes", DistinctProp::CreatureTypes),
        ("PlaneswalkerTypes", DistinctProp::PlaneswalkerTypes),
    ] {
        let set = filter::set(&json(SET)).expect("the set lowers");
        assert_eq!(
            filter::number(&distinct(name)),
            Ok(Num::Expr(Box::new(Expr::Distinct(set, p)))),
            "{name}"
        );
    }
}
