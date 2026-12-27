//! More activation conditions (`limits.condition`, CR 602.5b) lowered by
//! `lanes::act_cond_more`: a life total, different names or colours, a count
//! over the battlefield and the graveyard together, "fewer than" a count, two
//! conditions at once, an exhaust ability's condition, and the leaves a
//! permanent count now tests. The samples are written by hand in the parser's
//! shape: no card text.

gx_alloc::install!();

use gx_front::ir::ability::{Ability, ActCond, Limits};
use gx_front::ir::arith::{DistinctProp, History};
use gx_front::ir::filter::{CardType, Filter, ObjRef, PlayerRef, PlayerSet, Prop, Zone};
use gx_front::ir::value::{Cmp, Value};
use gx_front::json::{Value as J, parse};
use gx_front::lower::ability;

fn json(s: &str) -> J {
    parse(s.as_bytes()).expect("sample JSON parses")
}

const BODY: &str = r#"{"instructions":[{"kind":"Effect","args":{"operation":{"kind":"GainLife","args":{"players":{"kind":"One","args":{"kind":"AbilityController"}},"amount":{"kind":"Constant","args":1}}}}}]}"#;
const YOU: &str = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;

fn lower_with(condition: &str, keyword: &str, once: bool) -> Result<Ability, String> {
    ability::ability(&json(&format!(
        r#"{{"kind":"Activated","args":{{"origin":"Ordinary","cost":{{"parts":["TapSymbol"]}},
            "limits":{{"activators":null,"condition":{condition},"keyword":{keyword},"modifiers":[],"once":{once},"once_each_turn":false,"sorcery":false}},
            "body":{BODY}}}}}"#
    )))
}

fn lower(condition: &str) -> Result<Ability, String> {
    lower_with(condition, "null", false)
}

fn limits(condition: &str) -> Limits {
    match lower(condition) {
        Ok(Ability::Activated { limits, .. }) => limits,
        other => panic!("expected an activated ability, got {other:?}"),
    }
}

fn refused(condition: &str) {
    assert_eq!(lower(condition).err().as_deref(), Some("shape:activation limits"), "{condition}");
}

/// `left` compared with constant `n` by `cmp`.
fn compare(left: &str, cmp: &str, n: i64) -> String {
    format!(
        r#"{{"kind":"Compare","args":{{"left":{left},"test":{{"kind":"Compare","args":{{"comparison":"{cmp}","value":{{"kind":"Constant","args":{n}}}}}}}}}}}"#
    )
}

/// A count of the cards of the controller's `zone` passing `filter`.
fn cards(zone: &str, filter: &str) -> String {
    format!(
        r#"{{"kind":"CountObjects","args":{{"kind":"Zone","args":{{"filter":{filter},"kind":"Card","scope":{{"Players":{{"players":{YOU},"zone":"{zone}"}}}}}}}}}}"#
    )
}

/// A count of the permanents on the shared battlefield passing `filter`.
fn permanents(filter: &str) -> String {
    format!(
        r#"{{"kind":"CountObjects","args":{{"kind":"Zone","args":{{"filter":{filter},"kind":"Permanent","scope":{{"Shared":"Battlefield"}}}}}}}}"#
    )
}

/// "You control N or more" permanents passing `filter`.
fn controls(filter: &str, n: i64) -> String {
    compare(
        &format!(
            r#"{{"kind":"CountObjects","args":{{"kind":"Zone","args":{{"filter":{filter},"kind":"Permanent","scope":{{"Players":{{"players":{YOU},"zone":"Battlefield"}}}}}}}}}}"#
        ),
        "GreaterOrEqual",
        n,
    )
}

fn yours(f: &str) -> String {
    format!(r#"{{"kind":"AllOf","args":[{f},{{"kind":"ControlledBy","args":{YOU}}}]}}"#)
}

const GOAT: &str = r#"{"kind":"Subtype","args":"Goat"}"#;
const LAND: &str = r#"{"kind":"CardType","args":"Land"}"#;
const CREATURE: &str = r#"{"kind":"CardType","args":"Creature"}"#;
const YOUR_TURN: &str = r#"{"kind":"PlayerIsActive","args":{"kind":"AbilityController"}}"#;

/// CR 602.5b, 119.1: "only if you have N or more life"; another player's
/// life or another comparison refuses.
#[test]
fn a_life_total_lowers() {
    let life = |who: &str| format!(r#"{{"kind":"PlayerNumber","args":{{"number":"Life","player":{{"kind":"{who}"}}}}}}"#);
    assert_eq!(limits(&compare(&life("AbilityController"), "GreaterOrEqual", 30)).cond, Some(ActCond::LifeAtLeast(30)));
    refused(&compare(&life("AbilityController"), "Less", 30));
    refused(&compare(&life("AbilityController"), "GreaterOrEqual", 0));
}

/// CR 602.5b, 201.2, 105.2: different names among your lands, five colours
/// among your permanents (exactly five is at least five); another property,
/// another comparison or another player's permanents refuse.
#[test]
fn different_names_and_colours_lower() {
    let distinct = |filter: &str, prop: &str| {
        format!(r#"{{"kind":"CountDistinct","args":{{"objects":{{"kind":"Zone","args":{{"filter":{filter},"kind":"Permanent","scope":{{"Shared":"Battlefield"}}}}}},"property":"{prop}"}}}}"#)
    };
    assert_eq!(
        limits(&compare(&distinct(&yours(LAND), "Names"), "GreaterOrEqual", 6)).cond,
        Some(ActCond::DifferentAmong { prop: DistinctProp::Names, n: 6, filter: Filter::Type(CardType::Land) })
    );
    let mine = format!(r#"{{"kind":"ControlledBy","args":{YOU}}}"#);
    let five = ActCond::DifferentAmong { prop: DistinctProp::Colours, n: 5, filter: Filter::Any };
    assert_eq!(limits(&compare(&distinct(&mine, "Colors"), "Equal", 5)).cond, Some(five.clone()));
    assert_eq!(limits(&compare(&distinct(&mine, "Colors"), "GreaterOrEqual", 5)).cond, Some(five));
    refused(&compare(&distinct(&mine, "Colors"), "Equal", 3));
    refused(&compare(&distinct(&mine, "Names"), "Less", 3));
    refused(&compare(&distinct(LAND, "Names"), "GreaterOrEqual", 3));
}

/// CR 602.5b, 404.1: "Goats you control plus Goat cards in your graveyard",
/// in either order, "other" read on the battlefield alone; "a Goat card in
/// your graveyard or you control a Goat" is the same count of one. Two
/// different filters, another zone or another comparison refuse.
#[test]
fn a_count_over_both_zones_lowers() {
    let other = r#"{"kind":"Not","args":{"kind":"SameObject","args":{"kind":"Source"}}}"#;
    let board = permanents(&format!(r#"{{"kind":"AllOf","args":[{GOAT},{{"kind":"ControlledBy","args":{YOU}}},{other}]}}"#));
    let add = |a: &str, b: &str| format!(r#"{{"kind":"Add","args":[{a},{b}]}}"#);
    let want = ActCond::YardAndBoard {
        n: 3,
        filter: Filter::AllOf(vec![Filter::Subtype("Goat".into()), Filter::Not(Box::new(Filter::SameObject(ObjRef::Source)))]),
    };
    assert_eq!(limits(&compare(&add(&board, &cards("Graveyard", GOAT)), "GreaterOrEqual", 3)).cond, Some(want.clone()));
    assert_eq!(limits(&compare(&add(&cards("Graveyard", GOAT), &board), "GreaterOrEqual", 3)).cond, Some(want));
    refused(&compare(&add(&board, &cards("Graveyard", LAND)), "GreaterOrEqual", 3));
    refused(&compare(&add(&board, &cards("Hand", GOAT)), "GreaterOrEqual", 3));
    refused(&compare(&add(&board, &cards("Graveyard", GOAT)), "Equal", 3));
    let either = |a: &str, b: &str| format!(r#"{{"kind":"AnyOf","args":[{a},{b}]}}"#);
    let yard = compare(&cards("Graveyard", GOAT), "GreaterOrEqual", 1);
    let one = Some(ActCond::YardAndBoard { n: 1, filter: Filter::Subtype("Goat".into()) });
    assert_eq!(limits(&either(&yard, &controls(GOAT, 1))).cond, one);
    assert_eq!(limits(&either(&controls(GOAT, 1), &yard)).cond, one);
    refused(&either(&yard, &controls(LAND, 1)));
}

/// CR 602.5b, 402.1: "one or fewer cards in hand" and "you control no
/// creatures" are the `Not` of the count one higher; `Not` of anything else
/// refuses.
#[test]
fn fewer_than_a_count_lowers() {
    let any = r#"{"kind":"Any"}"#;
    assert_eq!(
        limits(&compare(&cards("Hand", any), "LessOrEqual", 1)).cond,
        Some(ActCond::Not(Box::new(ActCond::CardsIn { zone: Zone::Hand, n: 2, exact: false })))
    );
    let none = format!(r#"{{"kind":"Not","args":{}}}"#, controls(CREATURE, 1));
    assert_eq!(
        limits(&none).cond,
        Some(ActCond::Not(Box::new(ActCond::Controls { n: 1, filter: Filter::Type(CardType::Creature) })))
    );
    assert_eq!(
        limits(&compare(&cards("Graveyard", any), "Less", 3)).cond,
        Some(ActCond::Not(Box::new(ActCond::CardsIn { zone: Zone::Graveyard, n: 3, exact: false })))
    );
    refused(&compare(&cards("Hand", CREATURE), "LessOrEqual", 1));
    refused(&compare(&cards("Exile", any), "LessOrEqual", 1));
    // CR 102.1, 800.4: not "an opponent is the active player", so it refuses, alone or joined.
    let theirs = format!(r#"{{"kind":"Not","args":{YOUR_TURN}}}"#);
    refused(&theirs);
    refused(&format!(r#"{{"kind":"AllOf","args":[{theirs},{}]}}"#, controls(LAND, 1)));
    // CR 800.4j: the card data's own wording of it is refused by its own name; "an opponent's turn" stays.
    let active = |who: &str| {
        lower(&format!(
            r#"{{"kind":"ExistsPlayer","args":{{"binding":0,"players":{{"kind":"{who}","args":{{"kind":"AbilityController"}}}},"condition":{{"kind":"PlayerIsActive","args":{{"kind":"Bound","args":0}}}}}}}}"#
        ))
    };
    assert_eq!(active("OthersThan").err().as_deref(), Some("engine:not your turn without an active player"));
    assert!(active("OpponentsOf").is_ok());
}

/// CR 602.5b: "during your turn and only if a card left your graveyard this
/// turn" is both conditions; an arm that does not lower refuses the whole.
#[test]
fn two_conditions_lower() {
    let left = r#"{"kind":"EventHistory","args":{"event":{"Object":{"event":"LeavesGraveyard","objects":{"kind":"OwnedBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}}},"measure":"Occurrences","window":"ThisTurn"}}"#;
    let both = format!(r#"{{"kind":"AllOf","args":[{YOUR_TURN},{}]}}"#, compare(left, "GreaterOrEqual", 1));
    assert_eq!(
        limits(&both).cond,
        Some(ActCond::AllOf(vec![
            ActCond::YourTurn,
            ActCond::TurnHistory {
                who: PlayerSet::One(PlayerRef::You),
                history: History::LeftGraveyard,
                cmp: Cmp::Ge,
                n: 1
            },
        ]))
    );
    let bad = format!(r#"{{"kind":"AllOf","args":[{YOUR_TURN},{}]}}"#, compare(&cards("Exile", GOAT), "GreaterOrEqual", 1));
    refused(&bad);
}

/// CR 702.177a, 602.5b: an exhaust ability keeps both its once-only limit
/// and its condition; another keyword with a condition still refuses.
#[test]
fn an_exhaust_condition_lowers() {
    match lower_with(YOUR_TURN, r#""Exhaust""#, true) {
        Ok(Ability::Activated { limits, .. }) => {
            assert!(limits.once);
            assert_eq!(limits.cond, Some(ActCond::YourTurn));
        }
        other => panic!("expected an activated ability, got {other:?}"),
    }
    assert_eq!(lower_with(YOUR_TURN, r#""Exhaust""#, false).err().as_deref(), Some("shape:activation limits"));
    assert_eq!(lower_with(YOUR_TURN, r#""Boast""#, true).err().as_deref(), Some("shape:activation limits"));
}

/// CR 602.5b, 105.2c, 700.9, 506.4, 903.3: a permanent count tests
/// toughness, colourlessness, being modified or attacking, a commander you own.
#[test]
fn a_count_tests_more_leaves() {
    let all = |v: &[&str]| format!(r#"{{"kind":"AllOf","args":[{}]}}"#, v.join(","));
    let tough = r#"{"kind":"Property","args":{"property":"Toughness","test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":4}}}}}"#;
    assert_eq!(
        limits(&controls(&all(&[CREATURE, tough]), 1)).cond,
        Some(ActCond::Controls {
            n: 1,
            filter: Filter::AllOf(vec![Filter::Type(CardType::Creature), Filter::Compare(Prop::Toughness, Cmp::Ge, Value::Fixed(4))])
        })
    );
    for (leaf, want) in [
        (r#"{"kind":"Colorless"}"#, Filter::Colourless),
        (r#"{"kind":"Modified"}"#, Filter::Modified),
        (r#"{"kind":"Attacking"}"#, Filter::Attacking),
        (r#"{"kind":"State","args":"Commander"}"#, Filter::Commander),
    ] {
        assert_eq!(
            limits(&controls(&all(&[CREATURE, leaf]), 1)).cond,
            Some(ActCond::Controls { n: 1, filter: Filter::AllOf(vec![Filter::Type(CardType::Creature), want]) })
        );
    }
    let tapped = r#"{"kind":"Tapped"}"#;
    refused(&controls(&all(&[CREATURE, tapped]), 1));
}
