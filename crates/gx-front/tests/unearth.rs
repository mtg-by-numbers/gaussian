//! Unearth (`gx_front::lower::mech::kw3::unearth`; CR 702.84a): "Unearth
//! [cost]" lowers to `Keyword::Unearth` with its mana cost, which
//! `gx-compile::cycling::unearth` makes the graveyard ability. A cost with
//! `{X}` or a non-mana part refuses by the mechanic's name.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::keyword::Keyword;
use gx_front::json::{Value, parse};
use gx_front::lower::mech;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// An unearth node whose cost has the given parts.
fn node(parts: &str) -> Value {
    json(&format!(
        r#"{{"kind":"WithPresentation","args":{{"label":null,"reminder":true,"ability":
            {{"kind":"Mechanic","args":{{"amount":null,"cost":{{"parts":[{parts}]}},
            "filter":null,"mechanic":"Unearth"}}}}}}}}"#
    ))
}

/// CR 702.84a: unearth {2}{B} is the keyword with that cost.
#[test]
fn unearth_lowers_to_its_keyword_with_the_mana_cost() {
    let a = mech::ability(&node(r#"{"Mana":[{"Generic":2},{"Color":"Black"}]}"#))
        .expect("a mechanic")
        .expect("lowers");
    let Ability::Keyword(Keyword::Unearth(m)) = a else {
        panic!("the unearth keyword, got {a:?}");
    };
    assert_eq!(m.generic, 2);
    assert_eq!(m.x, 0);
    assert_eq!(m.pips.iter().map(|&p| u32::from(p)).sum::<u32>(), 1);
}

/// A cost with a non-mana part is not unearth as the engine builds it.
#[test]
fn unearth_with_another_cost_part_refuses_by_name() {
    let r =
        mech::ability(&node(r#"{"Mana":[{"Color":"Black"}]},{"Tap":null}"#)).expect("a mechanic");
    assert!(r.is_err(), "refuses: {r:?}");
    assert!(
        mech::missing(&["Mechanic::Unearth".to_owned()].into_iter().collect())
            .next()
            .is_none(),
        "unearth is a lowered mechanic"
    );
}

/// A madness node whose cost has the given parts.
fn madness(parts: &str) -> Value {
    json(&format!(
        r#"{{"kind":"WithPresentation","args":{{"label":null,"reminder":true,"ability":
            {{"kind":"Mechanic","args":{{"amount":null,"cost":{{"parts":[{parts}]}},
            "filter":null,"mechanic":"Madness"}}}}}}}}"#
    ))
}

/// CR 702.35a: madness {2}{B} is the keyword with that cost.
#[test]
fn madness_lowers_to_its_keyword_with_the_mana_cost() {
    let a = mech::ability(&madness(r#"{"Mana":[{"Generic":2},{"Color":"Black"}]}"#))
        .expect("a mechanic")
        .expect("lowers");
    let Ability::Keyword(Keyword::Madness(m)) = a else {
        panic!("the madness keyword, got {a:?}");
    };
    assert_eq!(m.generic, 2);
    assert_eq!(m.x, 0);
    assert_eq!(m.pips.iter().map(|&p| u32::from(p)).sum::<u32>(), 1);
    assert!(
        mech::missing(&["Mechanic::Madness".to_owned()].into_iter().collect())
            .next()
            .is_none(),
        "madness is a lowered mechanic"
    );
}

/// A madness cost with a non-mana part, or with `{X}`, refuses.
#[test]
fn madness_with_another_cost_part_or_x_refuses() {
    let r =
        mech::ability(&madness(r#"{"Mana":[{"Color":"Red"}]},{"Tap":null}"#)).expect("a mechanic");
    assert!(r.is_err(), "refuses: {r:?}");
    let r = mech::ability(&madness(r#"{"Mana":["X",{"Color":"Red"}]}"#)).expect("a mechanic");
    assert_eq!(r.err().as_deref(), Some("engine:mechanic Madness"));
}
