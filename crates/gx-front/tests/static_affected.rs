//! A static size that reads the object it changes (CR 613.4c): "each other [quality]" of a set that
//! has the quality is every one less one, and any other number of the object is `ObjRef::Bound`.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::arith::Expr;
use gx_front::ir::change::Change;
use gx_front::ir::filter::{Filter, ObjRef};
use gx_front::ir::value::Value;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;

const RAT: &str = r#"{"kind":"Subtype","args":"Rat"}"#;
const YOURS: &str =
    r#"{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}"#;
const OTHER: &str = r#"{"kind":"Not","args":{"kind":"SameObject","args":{"kind":"Affected"}}}"#;

/// The battlefield permanents that pass every one of `tests`.
fn set(tests: &[&str]) -> String {
    format!(
        r#"{{"kind":"Zone","args":{{"scope":{{"Shared":"Battlefield"}},"kind":"Permanent",
            "filter":{{"kind":"AllOf","args":[{}]}}}}}}"#,
        tests.join(",")
    )
}

/// The power of the pump of `affected` by `times` the objects of `counted`; its toughness is 0.
fn power(affected: &str, times: i32, counted: &str) -> Result<Value, String> {
    let body = format!(
        r#"{{"characteristics":{{"card_types":["Enchantment"],"supertypes":[],"subtypes":[],
            "mana_cost":[{{"Generic":2}}],"power_toughness":null}},"abilities":[{{"kind":"Static",
            "args":{{"kind":"Ordinary","affected":{{"Objects":{affected}}},"changes":[{{"kind":"Pump",
            "args":{{"power":{{"kind":"Multiply","args":[{{"kind":"Constant","args":{times}}},
            {{"kind":"CountObjects","args":{counted}}}]}},
            "toughness":{{"kind":"Constant","args":0}}}}}}]}}}}]}}"#
    );
    let face = FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json::parse(body.as_bytes()).expect("card json"),
    };
    let c = lower::lower(&face)?;
    let [Ability::Static(s)] = &c.abilities[..] else {
        panic!("one static: {:?}", c.abilities);
    };
    let [Change::PumpExpr { power, toughness }] = &s.changes[..] else {
        panic!("one pump: {:?}", s.changes);
    };
    assert_eq!(*toughness, Value::Fixed(0));
    Ok(power.clone())
}

/// Whether `v` reads the object itself.
fn reads_it(v: &Value) -> bool {
    format!("{v:?}").contains("Bound(0)")
}

#[test]
fn each_other_of_the_sets_own_quality_is_every_one_less_itself() {
    let rats = set(&[RAT, YOURS]);
    let v = power(&rats, 2, &set(&[RAT, OTHER, YOURS])).expect("lowers");
    let Value::Expr(e) = &v else { panic!("{v:?}") };
    let Expr::Add(Value::Fixed(-2), Value::Expr(m)) = &**e else {
        panic!("less itself, twice: {v:?}");
    };
    assert!(matches!(**m, Expr::Mul(Value::Fixed(2), Value::Count(_))));
    assert!(!reads_it(&v));
}

#[test]
fn each_other_of_a_quality_the_set_may_lack_still_reads_the_object() {
    // A creature that is no Rat has as many other Rats as there are Rats, a Rat one fewer.
    let creatures = set(&[r#"{"kind":"CardType","args":"Creature"}"#, YOURS]);
    let v = power(&creatures, 1, &set(&[RAT, OTHER, YOURS])).expect("lowers");
    assert!(reads_it(&v), "{v:?}");
}

#[test]
fn each_other_of_one_object_names_that_object() {
    let counted = set(&[RAT, OTHER]);
    for (on, is) in [
        (r#"{"kind":"Source"}"#, ObjRef::Source),
        (
            r#"{"kind":"AttachedTo","args":{"kind":"Source"}}"#,
            ObjRef::AttachedToSource,
        ),
    ] {
        let one = format!(r#"{{"kind":"One","args":{on}}}"#);
        let v = power(&one, 1, &counted).expect("lowers");
        let itself = format!("{:?}", Filter::Not(Box::new(Filter::SameObject(is))));
        assert!(format!("{v:?}").contains(&itself), "{v:?}");
    }
}
