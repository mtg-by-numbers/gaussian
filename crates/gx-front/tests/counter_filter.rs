//! `ObjectFilter::Counters` of a named kind lowers to `Filter::Counters`
//! (CR 122.1) under `Equal`, `LessOrEqual` and `GreaterOrEqual`. Every other
//! shape (a +1/+1 or -1/-1 pair, no kind, a strict comparison, a name the
//! engine has no id for) is the shared lowering's refusal, `ObjectFilter::Counters`
//! or the kind's own name.
//!
//! The samples are written by hand in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::filter::filter;
use gx_ir::filter::Filter;
use gx_ir::value::{Cmp, Value as Num};

fn lower(kind: &str, comparison: &str, value: &str) -> Result<Filter, String> {
    let s = format!(
        r#"{{"kind":"Counters","args":{{"kind":{kind},"comparison":"{comparison}","value":{value}}}}}"#
    );
    let v: Value = parse(s.as_bytes()).expect("sample JSON parses");
    filter(&v)
}

const FOUR: &str = r#"{"kind":"Constant","args":4}"#;

fn counters(kind: u8, cmp: Cmp, value: Num) -> Filter {
    Filter::Counters { kind, cmp, value }
}

/// CR 122.1: a named kind lowers to its counter-pool id, a comparison to its `Cmp`.
#[test]
fn a_named_kind_lowers_to_its_id() {
    let page = r#"{"Named":"PageCounter"}"#;
    let stun = r#"{"Named":"StunCounter"}"#;
    let cases = [
        (page, "GreaterOrEqual", 6, Cmp::Ge),
        (stun, "Equal", 5, Cmp::Eq),
        (stun, "LessOrEqual", 5, Cmp::Le),
    ];
    for (k, name, id, cmp) in cases {
        assert_eq!(
            lower(k, name, FOUR),
            Ok(counters(id, cmp, Num::Fixed(4))),
            "{k} {name}"
        );
    }
}

/// A strict comparison, a +1/+1 pair and no kind at all are not this lane's:
/// the shared lowering refuses the filter by its kind.
#[test]
fn what_the_lane_does_not_lower_refuses_by_kind() {
    let page = r#"{"Named":"PageCounter"}"#;
    for (k, name) in [
        (page, "Greater"),
        (page, "Less"),
        (page, "NotEqual"),
        (r#"{"PowerToughness":[1,1]}"#, "GreaterOrEqual"),
        ("null", "GreaterOrEqual"),
    ] {
        assert_eq!(
            lower(k, name, FOUR),
            Err("ObjectFilter::Counters".into()),
            "{k} {name}"
        );
    }
}

/// A named counter the engine has no id for refuses by its own name.
#[test]
fn an_unnamed_counter_refuses_by_name() {
    assert_eq!(
        lower(r#"{"Named":"QuestCounter"}"#, "GreaterOrEqual", FOUR),
        Err("CounterName::QuestCounter".into())
    );
}
