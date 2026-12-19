//! Lowering an `AnyOf` activation condition (`limits.condition`, CR 602.5b)
//! onto one `ActCond::Controls` of the union: each arm "you control a
//! permanent passing f" or "the source passes f", a source arm narrowed to the
//! source itself. The samples are written by hand in the parser's shape: no
//! card text.

gx_alloc::install!();

use gx_front::ir::ability::{Ability, ActCond, Limits};
use gx_front::ir::filter::{CardType, Filter, ObjRef, Supertype};
use gx_front::json::{Value as J, parse};
use gx_front::lower::ability;

fn json(s: &str) -> J {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// The body of "gain 1 life": one Effect instruction.
const BODY: &str = r#"{"instructions":[{"kind":"Effect","args":{"operation":{"kind":"GainLife","args":{"players":{"kind":"One","args":{"kind":"AbilityController"}},"amount":{"kind":"Constant","args":1}}}}}]}"#;

/// One `{T}` activated ability whose limits carry `condition`, activated by
/// its controller (`activators` null) or by any player.
fn activated(condition: &str, any_player: bool) -> J {
    let who = if any_player {
        r#"{"kind":"All"}"#
    } else {
        "null"
    };
    json(&format!(
        r#"{{"kind":"Activated","args":{{"origin":"Ordinary",
            "cost":{{"parts":["TapSymbol"]}},
            "limits":{{"activators":{who},"condition":{condition},"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":false}},
            "body":{BODY}}}}}"#
    ))
}

fn lower(condition: &str) -> Result<Ability, String> {
    ability::ability(&activated(condition, false))
}

fn limits(condition: &str) -> Limits {
    match lower(condition) {
        Ok(Ability::Activated { limits, .. }) => limits,
        other => panic!("expected an activated ability, got {other:?}"),
    }
}

fn any_of(arms: &[&str]) -> String {
    format!(r#"{{"kind":"AnyOf","args":[{}]}}"#, arms.join(","))
}

/// At least `n` of `test`, a `Compare` test on a constant.
fn at_least(n: i64) -> String {
    format!(
        r#"{{"kind":"Compare","args":{{"comparison":"GreaterOrEqual","value":{{"kind":"Constant","args":{n}}}}}}}"#
    )
}

/// "The source entered the battlefield this turn": the candidate-relative
/// history filter on the source.
fn source_entered() -> String {
    format!(
        r#"{{"kind":"ObjectMatches","args":{{"object":{{"kind":"Source"}},"filter":{{"kind":"Condition","args":{{"kind":"Compare","args":{{"left":{{"kind":"EventHistory","args":{{"event":{{"ZoneChange":{{"from":null,"objects":{{"kind":"SameObject","args":{{"kind":"Candidate"}}}},"to":"Battlefield"}}}},"measure":"Occurrences","window":"ThisTurn"}}}},"test":{}}}}}}}}}}}"#,
        at_least(1)
    )
}

/// "You control `n` or more permanents passing `filter`": the count of the
/// controller's battlefield.
fn you_control(filter: &str, n: i64) -> String {
    format!(
        r#"{{"kind":"Compare","args":{{"left":{{"kind":"CountObjects","args":{{"kind":"Zone","args":{{"filter":{filter},"kind":"Permanent","scope":{{"Players":{{"players":{{"kind":"One","args":{{"kind":"AbilityController"}}}},"zone":"Battlefield"}}}}}}}}}},"test":{}}}}}"#,
        at_least(n)
    )
}

const BASIC_LAND: &str = r#"{"kind":"AllOf","args":[{"kind":"Supertype","args":"Basic"},{"kind":"CardType","args":"Land"}]}"#;

fn basic_land() -> Filter {
    Filter::AllOf(vec![
        Filter::Supertype(Supertype::Basic),
        Filter::Type(CardType::Land),
    ])
}

/// "Activate only if this entered this turn or you control a basic land" (CR
/// 602.5b) is one count of at least one permanent: the source that entered
/// this turn, or a basic land. Two counts of one permanent are a union too.
#[test]
fn a_union_of_the_source_and_a_count_lowers_to_one_count() {
    let c = any_of(&[&source_entered(), &you_control(BASIC_LAND, 1)]);
    let want = ActCond::Controls {
        n: 1,
        filter: Filter::AnyOf(vec![
            Filter::AllOf(vec![
                Filter::SameObject(ObjRef::Source),
                Filter::EnteredThisTurn,
            ]),
            basic_land(),
        ]),
    };
    assert_eq!(limits(&c).cond, Some(want));

    let artifact = r#"{"kind":"CardType","args":"Artifact"}"#;
    let c = any_of(&[&you_control(artifact, 1), &you_control(BASIC_LAND, 1)]);
    let want = ActCond::Controls {
        n: 1,
        filter: Filter::AnyOf(vec![Filter::Type(CardType::Artifact), basic_land()]),
    };
    assert_eq!(limits(&c).cond, Some(want));
}

/// A union the one count cannot hold refuses `shape:activation limits`: one
/// arm, a count of two (two permanents, not one), an arm that is no count
/// ("during your turn"), a source arm on a leaf the count does not test (its
/// counters), and a union with a source arm that any player may activate (the
/// count reads the activator's permanents, not the source's controller's).
#[test]
fn a_union_the_count_cannot_hold_refuses() {
    let counters = r#"{"kind":"ObjectMatches","args":{"object":{"kind":"Source"},"filter":{"kind":"Counters","args":{"comparison":"GreaterOrEqual","kind":{"Named":"BrickCounter"},"value":{"kind":"Constant","args":3}}}}}"#;
    let your_turn = r#"{"kind":"PlayerIsActive","args":{"kind":"AbilityController"}}"#;
    for c in [
        any_of(&[&source_entered()]),
        any_of(&[&source_entered(), &you_control(BASIC_LAND, 2)]),
        any_of(&[&source_entered(), your_turn]),
        any_of(&[counters, &you_control(BASIC_LAND, 1)]),
    ] {
        assert_eq!(
            lower(&c).err().as_deref(),
            Some("shape:activation limits"),
            "{c}"
        );
    }
    let c = any_of(&[&source_entered(), &you_control(BASIC_LAND, 1)]);
    assert_eq!(
        ability::ability(&activated(&c, true)).err().as_deref(),
        Some("shape:activation limits")
    );
}
