//! "As long as this has four or more charge counters" (CR 611.3a, 122.1): an
//! `ObjectMatches` of the static's own source lowers to
//! `StaticCond::SourceMatches` over the source's filter; the two special
//! readings of the source (untapped, attacking) keep their own conditions.
//! Invented JSON only (no card text, no card names).

gx_alloc::install!();

use gx_front::json;
use gx_front::lower::ability;
use gx_ir::ability::Ability;
use gx_ir::filter::{CardType, Filter};
use gx_ir::statics::{Scope, StaticCond};
use gx_ir::value::{Cmp, Value};

const SELF: &str = r#"{"kind":"Source"}"#;

/// A `Conditional` static on the source itself: a pump under `condition`.
fn conditional(condition: &str) -> String {
    let pump = r#"{"kind":"Pump","args":{"power":{"kind":"Constant","args":1},"toughness":{"kind":"Constant","args":1}}}"#;
    let st = format!(
        r#"{{"kind":"Static","args":{{"kind":"Ordinary","affected":{{"Objects":{{"kind":"One","args":{SELF}}}}},"changes":[{pump}]}}}}"#
    );
    format!(
        r#"{{"kind":"Conditional","args":{{"condition":{condition},"then":[{st}],"otherwise":[]}}}}"#
    )
}

fn matches(object: &str, filter: &str) -> String {
    format!(r#"{{"kind":"ObjectMatches","args":{{"object":{object},"filter":{filter}}}}}"#)
}

fn lower(condition: &str) -> Result<(Scope, StaticCond), String> {
    let v = json::parse(conditional(condition).as_bytes()).expect("valid json");
    match ability::ability(&v)? {
        Ability::Static(s) => Ok((s.scope, s.cond.expect("a condition"))),
        other => panic!("expected a static ability, got {other:?}"),
    }
}

/// CR 122.1, 611.3a: "as long as this has four or more counters on it".
#[test]
fn the_source_has_counters() {
    let f = r#"{"kind":"Counters","args":{"kind":null,"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":4}}}"#;
    let (_, cond) = lower(&matches(SELF, f)).expect("lowers");
    assert_eq!(
        cond,
        StaticCond::SourceMatches(Box::new(Filter::Counters {
            kind: gx_ir::effect::Counter::EachKind,
            cmp: Cmp::Ge,
            value: Value::Fixed(4),
        }))
    );
}

/// CR 205.2: "as long as this is a creature" is a filter of the source.
#[test]
fn the_source_is_a_card_type() {
    let c = matches(SELF, r#"{"kind":"CardType","args":"Creature"}"#);
    let (_, cond) = lower(&c).expect("lowers");
    assert_eq!(
        cond,
        StaticCond::SourceMatches(Box::new(Filter::Type(CardType::Creature)))
    );
}

/// CR 110.5, 506.4: the two special arms keep their conditions.
#[test]
fn untapped_and_attacking_keep_their_own_conditions() {
    let untapped = matches(SELF, r#"{"kind":"Not","args":{"kind":"Tapped"}}"#);
    assert_eq!(lower(&untapped).expect("lowers").1, StaticCond::SourceUntapped);
    let attacking = matches(SELF, r#"{"kind":"Attacking"}"#);
    assert_eq!(lower(&attacking).expect("lowers").1, StaticCond::SourceAttacking);
}

/// An object other than the source keeps the kind refusal, a filter part the
/// shared lowering does not read keeps its own.
#[test]
fn other_shapes_keep_their_refusals() {
    let other = matches(r#"{"kind":"EventSubject"}"#, r#"{"kind":"CardType","args":"Creature"}"#);
    assert_eq!(lower(&other), Err("Condition::ObjectMatches".to_owned()));
    assert!(lower(&matches(SELF, r#"{"kind":"NoSuchFilter"}"#)).is_err());
}
