//! Encore (CR 702.141a; `gx_front::lower::mech::kw3::encore`): "Encore [cost]"
//! lowers to `Keyword::Encore` with its mana cost, which
//! `gx-compile::mech::encore` makes the graveyard ability. A cost with `{X}` or
//! a non-mana part, a filter or an amount refuses by the mechanic's name. A cost
//! that is the card's own mana cost is `Keyword::EncoreCost`, and a static may
//! grant it (#6278).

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

/// CR 118.6, 702.141a: encore whose cost is the mana cost of the card that has
/// it is the keyword with that cost.
#[test]
fn encore_at_its_own_mana_cost_lowers_to_the_cost_keyword() {
    use gx_front::ir::cost::{Cost, CostPart};
    use gx_front::ir::filter::ObjRef;
    let a = mech::ability(&node(r#"{"ManaCostOf":{"kind":"Source"}}"#, "null"))
        .expect("a mechanic")
        .expect("lowers");
    let want = Cost {
        parts: vec![CostPart::ManaCostOf(ObjRef::Source)],
    };
    assert_eq!(a, Ability::Keyword(Keyword::EncoreCost(Box::new(want))));
}

/// CR 118.6: the mana cost of an object other than the source stays refused
/// as the cost part.
#[test]
fn the_mana_cost_of_another_object_refuses_as_the_cost_part() {
    let parts = r#"{"ManaCostOf":{"kind":"AttachedTo","args":{"kind":"Source"}}}"#;
    let e = mech::ability(&node(parts, "null"))
        .expect("a mechanic")
        .expect_err("refuses");
    assert_eq!(e, "CostPart::ManaCostOf");
}

/// CR 702.141a, 113.6b, 613.1f: a static giving the artifact creature cards in
/// its controller's graveyard encore at each one's own mana cost lowers to the
/// granted keyword ability (invented IR in the grammar's shape).
#[test]
fn granted_encore_at_its_own_mana_cost_lowers_to_a_granted_ability() {
    use gx_front::ir::change::Change;
    use gx_front::ir::cost::{Cost, CostPart};
    use gx_front::ir::filter::ObjRef;
    let v = json(concat!(
        r#"{"kind":"Static","args":{"kind":"Ordinary","affected":{"Objects":{"kind":"Zone","args":"#,
        r#"{"kind":"Card","filter":{"kind":"AllOf","args":[{"kind":"CardType","args":"Artifact"},"#,
        r#"{"kind":"CardType","args":"Creature"}]},"scope":{"Players":{"players":{"kind":"One","#,
        r#""args":{"kind":"AbilityController"}},"zone":"Graveyard"}}}}},"changes":[{"kind":"GrantAbility","#,
        r#""args":{"kind":"Mechanic","args":{"amount":null,"cost":{"parts":[{"ManaCostOf":"#,
        r#"{"kind":"Source"}}]},"filter":null,"mechanic":"Encore"}}}]}}"#
    ));
    let Ok(Ability::Static(s)) = gx_front::lower::ability::ability(&v) else {
        panic!("a static");
    };
    let cost = Cost {
        parts: vec![CostPart::ManaCostOf(ObjRef::Source)],
    };
    let kw = Ability::Keyword(Keyword::EncoreCost(Box::new(cost)));
    assert_eq!(s.changes, vec![Change::GrantAbility(Box::new(kw))]);
}
