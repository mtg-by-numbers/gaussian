//! Lowering an activation condition (`limits.condition`, CR 602.5b) onto
//! `gx_ir::ability::ActCond`: the two shapes the release writes, and the
//! refusals for anything the engine leg cannot test. The samples are written
//! by hand in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::ability::{Ability, ActCond, Limits};
use gx_front::ir::filter::{CardType, Filter, Prop};
use gx_front::ir::value::{Cmp, Value};
use gx_front::json::{Value as J, parse};
use gx_front::lower::ability;

fn json(s: &str) -> J {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// The body of "gain 1 life": one Effect instruction.
const BODY: &str = r#"{"instructions":[{"kind":"Effect","args":{"operation":{"kind":"GainLife","args":{"players":{"kind":"One","args":{"kind":"AbilityController"}},"amount":{"kind":"Constant","args":1}}}}}]}"#;

/// One `{T}` activated ability whose limits carry `condition`.
fn activated(condition: &str) -> J {
    json(&format!(
        r#"{{"kind":"Activated","args":{{"origin":"Ordinary",
            "cost":{{"parts":["TapSymbol"]}},
            "limits":{{"activators":null,"condition":{condition},"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":false}},
            "body":{BODY}}}}}"#
    ))
}

fn lower(condition: &str) -> Result<Ability, String> {
    ability::ability(&activated(condition))
}

fn limits(condition: &str) -> Limits {
    match lower(condition) {
        Ok(Ability::Activated { limits, .. }) => limits,
        other => panic!("expected an activated ability, got {other:?}"),
    }
}

/// "Activate only if you control a creature with power 4 or greater": one
/// `Controls` with a power atom, the controller leaf the engine adds.
#[test]
fn a_controls_condition_lowers_to_its_count_and_filter() {
    let c = r#"{"kind":"Compare","args":{"left":{"kind":"CountObjects","args":{"kind":"Zone","args":{"scope":{"Players":{"zone":"Battlefield","players":{"kind":"One","args":{"kind":"AbilityController"}}}},"kind":"Permanent","filter":{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"Property","args":{"property":"Power","test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":4}}}}}]}}}},"test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":1}}}}}"#;
    let want = ActCond::Controls {
        n: 1,
        filter: Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Compare(Prop::Power, Cmp::Ge, Value::Fixed(4)),
        ]),
    };
    assert_eq!(limits(c).cond, Some(want));
}

/// "Activate only if you control five or more Gnomes": a count compared with
/// a constant, its controller leaf removed and the one-element `AllOf`
/// unwrapped.
#[test]
fn a_count_condition_lowers_to_a_subtype_and_a_count() {
    let c = r#"{"kind":"Compare","args":{"left":{"kind":"CountObjects","args":{"kind":"Zone","args":{
        "filter":{"kind":"AllOf","args":[
            {"kind":"Subtype","args":"Gnome"},
            {"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}
        ]},"kind":"Permanent","scope":{"Shared":"Battlefield"}}}},"test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":5}}}}}"#;
    let want = ActCond::Controls {
        n: 5,
        filter: Filter::Subtype("Gnome".into()),
    };
    assert_eq!(limits(c).cond, Some(want));
}

/// A condition the engine leg cannot test refuses `shape:activation limits`.
#[test]
fn an_unsupported_condition_refuses() {
    for c in [
        r#"{"kind":"YourTurn"}"#,
        // Not the ability's controller.
        r#"{"kind":"Compare","args":{"left":{"kind":"CountObjects","args":{"kind":"Zone","args":{"scope":{"Players":{"zone":"Battlefield","players":{"kind":"One","args":{"kind":"One","args":{"kind":"You"}}}}},"kind":"Permanent","filter":{"kind":"CardType","args":"Creature"}}}},"test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":1}}}}}"#,
        // Out of the 1..=255 range.
        r#"{"kind":"Compare","args":{"left":{"kind":"CountObjects","args":{"kind":"Zone","args":{"scope":{"Players":{"zone":"Battlefield","players":{"kind":"One","args":{"kind":"AbilityController"}}}},"kind":"Permanent","filter":{"kind":"CardType","args":"Creature"}}}},"test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":0}}}}}"#,
        r#"{"kind":"Compare","args":{"left":{"kind":"CountObjects","args":{"kind":"Zone","args":{"scope":{"Players":{"zone":"Battlefield","players":{"kind":"One","args":{"kind":"AbilityController"}}}},"kind":"Permanent","filter":{"kind":"CardType","args":"Creature"}}}},"test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":300}}}}}"#,
        // A leaf the leg does not test.
        r#"{"kind":"Compare","args":{"left":{"kind":"CountObjects","args":{"kind":"Zone","args":{"scope":{"Players":{"zone":"Battlefield","players":{"kind":"One","args":{"kind":"AbilityController"}}}},"kind":"Permanent","filter":{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"Tapped"}]}}}},"test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":1}}}}}"#,
    ] {
        assert_eq!(
            lower(c).map(|a| format!("{a:?}")),
            Err("shape:activation limits".to_owned()),
            "{c}"
        );
    }
}

/// CR 602.5b, 102.1: "activate only during your turn".
#[test]
fn your_turn_lowers() {
    let c = r#"{"kind":"PlayerIsActive","args":{"kind":"AbilityController"}}"#;
    assert_eq!(limits(c).cond, Some(ActCond::YourTurn));
    // Another player's turn keeps the refusal.
    let other = r#"{"kind":"PlayerIsActive","args":{"kind":"Target","args":{"slot":0,"index":0}}}"#;
    assert_eq!(
        lower(other).err().as_deref(),
        Some("shape:activation limits")
    );
}

/// A count of every card in one of the activator's zones.
fn cards(zone: &str, filter: &str, cmp: &str, n: i64) -> String {
    format!(
        r#"{{"kind":"Compare","args":{{"left":{{"kind":"CountObjects","args":{{"kind":"Zone","args":{{
            "filter":{filter},"kind":"Card",
            "scope":{{"Players":{{"players":{{"kind":"One","args":{{"kind":"AbilityController"}}}},"zone":"{zone}"}}}}}}}}}},
            "test":{{"kind":"Compare","args":{{"comparison":"{cmp}","value":{{"kind":"Constant","args":{n}}}}}}}}}}}"#
    )
}

/// CR 602.5b, 404.1, 402.1: "seven or more cards in your graveyard" and "no
/// cards in hand"; a filtered count and another comparison refuse.
#[test]
fn cards_in_a_zone_lower() {
    use gx_front::ir::filter::Zone;
    let any = r#"{"kind":"Any"}"#;
    assert_eq!(
        limits(&cards("Graveyard", any, "GreaterOrEqual", 7)).cond,
        Some(ActCond::CardsIn {
            zone: Zone::Graveyard,
            n: 7,
            exact: false
        })
    );
    assert_eq!(
        limits(&cards("Hand", any, "Equal", 0)).cond,
        Some(ActCond::CardsIn {
            zone: Zone::Hand,
            n: 0,
            exact: true
        })
    );
    let creature = r#"{"kind":"CardType","args":"Creature"}"#;
    for c in [
        cards("Graveyard", creature, "GreaterOrEqual", 2),
        cards("Graveyard", any, "Less", 3),
        cards("Hand", any, "GreaterOrEqual", 0),
    ] {
        assert_eq!(
            lower(&c).err().as_deref(),
            Some("shape:activation limits"),
            "{c}"
        );
    }
}

/// A "you control N or more <filter>" count over the controller's own
/// battlefield, with `filter` as the release writes it.
fn controls_where(filter: &str) -> String {
    format!(
        r#"{{"kind":"Compare","args":{{"left":{{"kind":"CountObjects","args":{{"kind":"Zone","args":{{"scope":{{"Players":{{"zone":"Battlefield","players":{{"kind":"One","args":{{"kind":"AbilityController"}}}}}}}},"kind":"Permanent","filter":{filter}}}}}}},"test":{{"kind":"Compare","args":{{"comparison":"GreaterOrEqual","value":{{"kind":"Constant","args":1}}}}}}}}}}"#
    )
}

/// CR 602.5b, 109.5: "activate only if you control a Forest or an Island"
/// keeps the union as one `AnyOf` filter of its members.
#[test]
fn a_union_of_subtypes_lowers() {
    let f = r#"{"kind":"AnyOf","args":[{"kind":"Subtype","args":"Forest"},{"kind":"Subtype","args":"Island"}]}"#;
    let want = ActCond::Controls {
        n: 1,
        filter: Filter::AnyOf(vec![
            Filter::Subtype("Forest".into()),
            Filter::Subtype("Island".into()),
        ]),
    };
    assert_eq!(limits(&controls_where(f)).cond, Some(want));
}

/// A union of a card type and a power test lowers; a member the leg does not
/// test (a tapped state) still refuses the whole union by name.
#[test]
fn a_union_of_type_and_power_lowers_and_an_untested_member_refuses() {
    let power = r#"{"kind":"Property","args":{"property":"Power","test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":4}}}}}"#;
    let f =
        format!(r#"{{"kind":"AnyOf","args":[{{"kind":"CardType","args":"Artifact"}},{power}]}}"#);
    let want = ActCond::Controls {
        n: 1,
        filter: Filter::AnyOf(vec![
            Filter::Type(CardType::Artifact),
            Filter::Compare(Prop::Power, Cmp::Ge, Value::Fixed(4)),
        ]),
    };
    assert_eq!(limits(&controls_where(&f)).cond, Some(want));
    let bad =
        r#"{"kind":"AnyOf","args":[{"kind":"CardType","args":"Artifact"},{"kind":"Tapped"}]}"#;
    assert_eq!(
        lower(&controls_where(bad)).err().as_deref(),
        Some("shape:activation limits")
    );
}

/// An `ObjectMatches` condition over `object` with `filter`, as the release
/// writes "activate only if this is a creature".
fn matches_cond(object: &str, filter: &str) -> String {
    format!(r#"{{"kind":"ObjectMatches","args":{{"object":{object},"filter":{filter}}}}}"#)
}

/// CR 602.5b: "activate only if this is a creature" and "only if this
/// creature's power is 4 or greater" test the source itself.
#[test]
fn a_source_condition_lowers_to_its_filter() {
    let src = r#"{"kind":"Source"}"#;
    let creature = r#"{"kind":"CardType","args":"Creature"}"#;
    assert_eq!(
        limits(&matches_cond(src, creature)).cond,
        Some(ActCond::SourceMatches(Filter::Type(CardType::Creature)))
    );
    let power = r#"{"kind":"Property","args":{"property":"Power","test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":4}}}}}"#;
    assert_eq!(
        limits(&matches_cond(src, power)).cond,
        Some(ActCond::SourceMatches(Filter::Compare(
            Prop::Power,
            Cmp::Ge,
            Value::Fixed(4)
        )))
    );
}

/// Another object, or a leaf the leg does not test (a state, a counter),
/// keeps the refusal by name.
#[test]
fn a_source_condition_over_another_object_or_an_untested_leaf_refuses() {
    let creature = r#"{"kind":"CardType","args":"Creature"}"#;
    let attached = r#"{"kind":"AttachedTo","args":{"kind":"Source"}}"#;
    let tapped = r#"{"kind":"Tapped"}"#;
    for c in [
        matches_cond(attached, creature),
        matches_cond(r#"{"kind":"Source"}"#, tapped),
        matches_cond(r#"{"kind":"Source"}"#, r#"{"kind":"Attacking"}"#),
    ] {
        assert_eq!(
            lower(&c).err().as_deref(),
            Some("shape:activation limits"),
            "{c}"
        );
    }
}
