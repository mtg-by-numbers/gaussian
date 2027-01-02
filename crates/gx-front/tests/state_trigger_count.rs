//! A state trigger over a count of permanents (`EventSpec::State` whose condition
//! compares a `CountObjects` with a number, CR 603.8) lowers to
//! [`TriggerEvent::State`] over that condition.
//! The samples are hand-written in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::ability::trigger_event;
use gx_ir::ability::TriggerEvent;
use gx_ir::filter::{Filter, ObjRef, ObjSet};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value as Num};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// `{"State":...}` over `count` of the battlefield permanents passing `filter`,
/// compared by `cmp` with `n`.
fn state(filter: &str, cmp: &str, n: i32) -> Value {
    let text = r#"{"State":{"condition":{"kind":"Compare","args":{"left":{"kind":"CountObjects",
        "args":{"kind":"Zone","args":{"kind":"Permanent","scope":{"Shared":"Battlefield"},
        "filter":FILTER}}},"test":{"kind":"Compare","args":{"comparison":"CMP",
        "value":{"kind":"Constant","args":NUM}}}}}}}"#;
    json(
        &text
            .replace("FILTER", filter)
            .replace("CMP", cmp)
            .replace("NUM", &n.to_string()),
    )
}

const MINE: &str = r#"{"kind":"AllOf","args":[{"kind":"Subtype","args":"Island"},
    {"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}]}"#;
const OTHER_MINE: &str = r#"{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},
    {"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}},
    {"kind":"Not","args":{"kind":"SameObject","args":{"kind":"Source"}}}]}"#;

fn lowered(v: &Value) -> (ObjSet, Cmp, i32) {
    match trigger_event(v).expect("lowers") {
        TriggerEvent::State(k) => match *k {
            Cond::Compare(Num::Count(set), op, Num::Fixed(n)) => (*set, op, n),
            other => panic!("not a count: {other:?}"),
        },
        other => panic!("not a state: {other:?}"),
    }
}

/// CR 603.8: "when you control no Islands" is a count of zero.
#[test]
fn no_permanents_lowers_to_a_count_of_zero() {
    let (set, op, n) = lowered(&state(MINE, "Equal", 0));
    assert_eq!((op, n), (Cmp::Eq, 0));
    assert!(matches!(set, ObjSet::Zone { .. }));
}

/// "Is more than 0" keeps its comparison.
#[test]
fn more_than_none_keeps_its_comparison() {
    let (_, op, n) = lowered(&state(MINE, "Greater", 0));
    assert_eq!((op, n), (Cmp::Gt, 0));
}

/// CR 109.2: "no other creatures" keeps the source's exclusion in the filter.
#[test]
fn another_keeps_the_source_exclusion() {
    let (set, _, _) = lowered(&state(OTHER_MINE, "Equal", 0));
    let ObjSet::Zone { filter, .. } = set else {
        panic!("not a zone set");
    };
    let not_me = Filter::Not(Box::new(Filter::SameObject(ObjRef::Source)));
    assert!(format!("{filter:?}").contains(&format!("{not_me:?}")));
}

/// Any condition is a state (CR 603.8); what the row cannot ask is refused as it compiles.
#[test]
fn another_comparison_is_a_state_too() {
    let v = json(
        r#"{"State":{"condition":{"kind":"Compare","args":{"left":{"kind":"Constant","args":3},
        "test":{"kind":"Compare","args":{"comparison":"Equal","value":{"kind":"Constant","args":0}}}}}}}"#,
    );
    let Ok(TriggerEvent::State(c)) = trigger_event(&v) else {
        panic!("a state");
    };
    let want = Cond::Compare(Num::Fixed(3), Cmp::Eq, Num::Fixed(0));
    assert_eq!(*c, want);
}
