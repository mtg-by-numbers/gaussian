//! A static ability that works from its owner's graveyard (CR 113.6b): the
//! `Scoped` node's condition lowers onto the inner static, and every other
//! shape refuses by name. Hand-written parser JSON, no card text.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::ability;
use gx_ir::ability::Ability;
use gx_ir::change::Change;
use gx_ir::filter::{Filter, Relation};
use gx_ir::keyword::Keyword;
use gx_ir::scoped::ScopeZone;
use gx_ir::statics::{Scope, StaticCond};

/// The objects the static affects: creatures its controller controls.
const YOURS: &str = r#"{"Objects":{"kind":"Zone","args":{"scope":{"Shared":"Battlefield"},"kind":"Permanent","filter":{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}]}}}}"#;
const THIS: &str = r#"{"Objects":{"kind":"One","args":{"kind":"Source"}}}"#;
const HASTE: &str = r#"{"kind":"GrantKeyword","args":{"kind":"Haste"}}"#;
/// "You control a Mountain" as the parser's `Compare` of a battlefield count.
const MOUNTAIN: &str = r#"{"kind":"Compare","args":{"left":{"kind":"CountObjects","args":{"kind":"Zone","args":{"scope":{"Players":{"zone":"Battlefield","players":{"kind":"One","args":{"kind":"AbilityController"}}}},"kind":"Permanent","filter":{"kind":"Subtype","args":"Mountain"}}}},"test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":1}}}}}"#;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// A graveyard `Scoped` around a static over `affected` with `condition`.
fn yard(affected: &str, condition: &str) -> Value {
    json(&format!(
        r#"{{"kind":"Scoped","args":{{"zones":["Graveyard"],"condition":{condition},"ability":{{"kind":"Static","args":{{"kind":"Ordinary","affected":{affected},"changes":[{HASTE}]}}}}}}}}"#
    ))
}

fn refusal(v: &Value) -> String {
    ability::ability(v).expect_err("the shape refuses")
}

/// CR 113.6b, 611.3a: the graveyard scope's count condition is the static's.
#[test]
fn the_scope_condition_lowers_onto_the_static() {
    let Ok(Ability::Scoped(x)) = ability::ability(&yard(YOURS, MOUNTAIN)) else {
        panic!("not scoped");
    };
    assert_eq!(x.zone, ScopeZone::Graveyard);
    assert!(!x.cycling);
    let Ability::Static(s) = &x.ability else {
        panic!("not a static");
    };
    assert!(matches!(s.scope, Scope::Objects(_)));
    assert_eq!(s.changes, vec![Change::GrantKeyword(Keyword::Haste)]);
    let Some(StaticCond::ControlsWhere { filter, n }) = &s.cond else {
        panic!("no controls condition: {:?}", s.cond);
    };
    assert_eq!(*n, 1);
    let want = Filter::AllOf(vec![
        Filter::Permanent,
        Filter::Subtype("Mountain".to_owned()),
        Filter::Controller(Relation::You),
    ]);
    assert_eq!(**filter, want);
}

/// With no condition the static is unconditional but still in the graveyard.
#[test]
fn a_scope_without_a_condition_lowers_unconditional() {
    let Ok(Ability::Scoped(x)) = ability::ability(&yard(YOURS, "null")) else {
        panic!("not scoped");
    };
    assert!(matches!(&x.ability, Ability::Static(s) if s.cond.is_none()));
}

/// Other shapes refuse by name, never dropped: a source or attached subject,
/// and a condition the static reading does not know.
#[test]
fn other_shapes_refuse_by_name() {
    assert_eq!(
        refusal(&yard(THIS, "null")),
        "shape:scoped graveyard static"
    );
    assert_eq!(refusal(&yard(YOURS, r#"{"kind":"Any"}"#)), "Condition::Any");
}
