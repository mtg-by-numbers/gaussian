//! `ObjectFilter::Counters` lowers to `Filter::Counters` (CR 122.1): a named
//! kind, a +1/+1 or -1/-1 counter, or no kind at all (a counter of any kind),
//! against each comparison a card uses; an even/odd match, a kind the engine
//! has no id for and a keyword-style power pair refuse by name.
//!
//! The samples are written by hand in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::filter::filter;
use gx_ir::effect::Counter;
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
const ZERO: &str = r#"{"kind":"Constant","args":0}"#;

fn counters(kind: Counter, cmp: Cmp, n: i32) -> Filter {
    Filter::Counters {
        kind,
        cmp,
        value: Num::Fixed(n),
    }
}

/// CR 122.1: a named kind lowers to its counter-pool id.
#[test]
fn a_named_kind_lowers_to_its_id() {
    assert_eq!(
        lower(r#"{"Named":"PageCounter"}"#, "GreaterOrEqual", FOUR),
        Ok(counters(Counter::Page, Cmp::Ge, 4))
    );
    assert_eq!(
        lower(r#"{"Named":"StunCounter"}"#, "Equal", FOUR),
        Ok(counters(Counter::Stun, Cmp::Eq, 4))
    );
}

/// CR 122.1a: a +1/+1 and a -1/-1 counter are kinds of their own.
#[test]
fn a_power_toughness_pair_lowers_to_its_id() {
    assert_eq!(
        lower(r#"{"PowerToughness":[1,1]}"#, "Greater", ZERO),
        Ok(counters(Counter::PlusOne, Cmp::Gt, 0))
    );
    assert_eq!(
        lower(r#"{"PowerToughness":[-1,-1]}"#, "GreaterOrEqual", FOUR),
        Ok(counters(Counter::MinusOne, Cmp::Ge, 4))
    );
}

/// CR 122.1: no kind counts counters of every kind (the byte `0xff`).
#[test]
fn no_kind_counts_every_kind() {
    assert_eq!(
        lower("null", "Greater", ZERO),
        Ok(counters(Counter::EachKind, Cmp::Gt, 0))
    );
    assert_eq!(lower("null", "Equal", ZERO), Ok(counters(Counter::EachKind, Cmp::Eq, 0)));
}

/// Every comparison a card uses maps to its own `Cmp`.
#[test]
fn each_comparison_maps() {
    let k = r#"{"PowerToughness":[1,1]}"#;
    for (name, cmp) in [
        ("Equal", Cmp::Eq),
        ("Less", Cmp::Lt),
        ("LessOrEqual", Cmp::Le),
        ("Greater", Cmp::Gt),
        ("GreaterOrEqual", Cmp::Ge),
    ] {
        assert_eq!(lower(k, name, FOUR), Ok(counters(Counter::PlusOne, cmp, 4)), "{name}");
    }
}

/// An even/odd match of one kind (CR 122.1), a kind with no id and a power pair that is not a
/// counter kind refuse, each by its own name.
#[test]
fn what_has_no_atom_refuses() {
    let k = r#"{"PowerToughness":[1,1]}"#;
    let same = lower(k, "SameParity", ZERO).expect_err("an even/odd count of one kind has no atom");
    assert_eq!(same, "shape:counter parity kind");
    assert_eq!(
        lower(r#"{"Named":"TicketCounter"}"#, "Greater", ZERO),
        Err("shape:player counter filter".into())
    );
    // CR 122.1c: a shield counter has an id, so a filter counts it.
    assert_eq!(
        lower(r#"{"Named":"ShieldCounter"}"#, "Greater", ZERO),
        Ok(counters(Counter::Shield, Cmp::Gt, 0))
    );
    assert_eq!(
        lower(r#"{"PowerToughness":[0,-1]}"#, "Greater", ZERO),
        Ok(counters(Counter::Pt(0x76), Cmp::Gt, 0))
    );
    assert_eq!(
        lower(r#"{"PowerToughness":[3,3]}"#, "Greater", ZERO),
        Err("CounterKind::PowerToughness".into())
    );
}

/// A threshold that is not a constant lowers (the compiler refuses it by name).
#[test]
fn the_announced_x_lowers_as_a_value() {
    assert_eq!(
        lower(
            r#"{"PowerToughness":[1,1]}"#,
            "Less",
            r#"{"kind":"AnnouncedX"}"#
        ),
        Ok(Filter::Counters {
            kind: gx_ir::effect::Counter::PlusOne,
            cmp: Cmp::Lt,
            value: Num::X
        })
    );
}
