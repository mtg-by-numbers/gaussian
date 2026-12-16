//! Encore (CR 702.141a; `gx_front::lower::mech::kw3::encore`): "Encore [cost]"
//! lowers to `Keyword::Encore` with its mana cost, which
//! `gx-compile::mech::encore` makes the graveyard ability. A cost with `{X}` or
//! a non-mana part, a filter or an amount refuses by the mechanic's name.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::keyword::Keyword;
use gx_front::json::{Value, parse};
use gx_front::lower::mech;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// An encore node with the given cost parts and `filter` (JSON).
fn node(parts: &str, filter: &str) -> Value {
    json(&format!(
        r#"{{"kind":"WithPresentation","args":{{"label":null,"reminder":true,"ability":
            {{"kind":"Mechanic","args":{{"amount":null,"cost":{{"parts":[{parts}]}},
            "filter":{filter},"mechanic":"Encore"}}}}}}}}"#
    ))
}

/// CR 702.141a: encore {4}{U}{U} is the keyword with that cost.
#[test]
fn encore_lowers_to_its_keyword_with_the_mana_cost() {
    let a = mech::ability(&node(
        r#"{"Mana":[{"Generic":4},{"Color":"Blue"},{"Color":"Blue"}]}"#,
        "null",
    ))
    .expect("a mechanic")
    .expect("lowers");
    let Ability::Keyword(Keyword::Encore(m)) = a else {
        panic!("the encore keyword, got {a:?}");
    };
    assert_eq!(m.generic, 4);
    assert_eq!(m.x, 0);
    assert_eq!(m.pips.iter().map(|&p| u32::from(p)).sum::<u32>(), 2);
}

/// A non-mana part, `{X}` or a filter stays refused.
#[test]
fn encore_with_more_than_mana_or_x_or_a_filter_refuses_by_name() {
    for (parts, filter) in [
        (r#"{"Mana":[{"Color":"Black"}]},{"Tap":null}"#, "null"),
        (r#"{"Mana":["X"]}"#, "null"),
        (r#"{"Mana":["X"]}"#, r#"{"kind":"Type","args":"Creature"}"#),
    ] {
        let r = mech::ability(&node(parts, filter)).expect("a mechanic");
        let e = r.expect_err("refuses");
        assert!(e == "engine:mechanic Encore" || e.contains("Tap"), "{e}");
    }
}

/// CR 702.141a, 202.1a: granted encore whose cost is `ManaCostOf(Source)` lowers.
#[test]
fn encore_mana_cost_of_source_lowers() {
    let a = mech::ability(&node(r#"{"ManaCostOf":{"kind":"Source"}}"#, "null"))
        .expect("a mechanic")
        .expect("encore equal to its own mana cost lowers");
    assert_eq!(a, Ability::Keyword(Keyword::EncoreOwnCost));
}
