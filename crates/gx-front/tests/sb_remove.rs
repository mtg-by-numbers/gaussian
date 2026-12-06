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
    let any = lowered(&remove("null", ONE, "null")).expect_err("refused");
    assert_eq!(any, "shape:counter removal kind");
    let chosen =
        lowered(&remove(r#"{"PowerToughness":[-1,-1]}"#, ONE, r#""Chosen""#)).expect_err("refused");
    assert_eq!(chosen, "shape:counter removal selection");
}
