//! "As long as enchanted creature is red" (CR 611.3a, 303.4, 301.5): an
//! `ObjectMatches` of the object the source is attached to lowers to
//! `StaticCond::HostMatches` over the host's filter; every other object keeps
//! its kind refusal. Invented JSON only (no card text, no card names).

gx_alloc::install!();

use gx_front::json;
use gx_front::lower::ability;
use gx_ir::ability::Ability;
use gx_ir::filter::{CardType, Colour, Filter};
use gx_ir::statics::{Scope, StaticCond};

/// The enchanted object: the object the source is attached to.
const HOST: &str = r#"{"kind":"AttachedTo","args":{"kind":"Source"}}"#;

/// A `Conditional` static over the attached object: a pump under `condition`.
fn conditional(condition: &str) -> String {
    let pump = r#"{"kind":"Pump","args":{"power":{"kind":"Constant","args":1},"toughness":{"kind":"Constant","args":1}}}"#;
    let st = format!(
        r#"{{"kind":"Static","args":{{"kind":"Ordinary","affected":{{"Objects":{{"kind":"One","args":{HOST}}}}},"changes":[{pump}]}}}}"#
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

/// CR 611.3a, 105.1: "as long as enchanted creature is red".
#[test]
fn the_host_is_a_colour() {
    let c = matches(HOST, r#"{"kind":"Color","args":"Red"}"#);
    let (scope, cond) = lower(&c).expect("lowers");
    assert_eq!(scope, Scope::Attached);
    assert_eq!(
        cond,
        StaticCond::HostMatches(Box::new(Filter::Colour(Colour::R)))
    );
}

/// CR 611.3a, 205.2: "as long as enchanted permanent is a creature".
#[test]
fn the_host_is_a_card_type() {
    let c = matches(HOST, r#"{"kind":"CardType","args":"Creature"}"#);
    let (_, cond) = lower(&c).expect("lowers");
    assert_eq!(
        cond,
        StaticCond::HostMatches(Box::new(Filter::Type(CardType::Creature)))
    );
}

/// A filter part the shared lowering does not read keeps its refusal, and an
/// object other than the source's host keeps the kind refusal.
#[test]
fn other_shapes_keep_their_refusals() {
    let other = matches(
        r#"{"kind":"EventSubject"}"#,
        r#"{"kind":"Color","args":"Red"}"#,
    );
    assert_eq!(lower(&other), Err("Condition::ObjectMatches".to_owned()));
    let unread = matches(HOST, r#"{"kind":"NoSuchFilter"}"#);
    assert!(lower(&unread).is_err());
}
