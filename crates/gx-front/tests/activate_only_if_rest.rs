//! The last activation conditions of `shape:activation limits` (CR 602.5b)
//! lowered by `lanes::act_cond_more`: cards the activator owns in exile, a
//! test of the permanent the source is attached to, an opponent with more
//! permanents of a kind than the activator, and a per-turn maximum that is a
//! count. The samples are written by hand in the parser's shape: no card
//! text.

gx_alloc::install!();

use gx_front::ir::ability::{Ability, ActCond, Limits};
use gx_front::ir::filter::{CardType, Colour, Filter, Supertype};
use gx_front::ir::flow::{Cond, Measure};
use gx_front::json::{Value as J, parse};
use gx_front::lower::ability;

fn json(s: &str) -> J {
    parse(s.as_bytes()).expect("sample JSON parses")
}

const BODY: &str = r#"{"instructions":[{"kind":"Effect","args":{"operation":{"kind":"GainLife","args":{"players":{"kind":"One","args":{"kind":"AbilityController"}},"amount":{"kind":"Constant","args":1}}}}}]}"#;
const YOU: &str = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;

fn lower_with(condition: &str, modifiers: &str) -> Result<Ability, String> {
    ability::ability(&json(&format!(
        r#"{{"kind":"Activated","args":{{"origin":"Ordinary","cost":{{"parts":["TapSymbol"]}},
            "limits":{{"activators":null,"condition":{condition},"keyword":null,"modifiers":{modifiers},"once":false,"once_each_turn":false,"sorcery":false}},
            "body":{BODY}}}}}"#
    )))
}

fn limits_of(r: Result<Ability, String>) -> Limits {
    match r {
        Ok(Ability::Activated { limits, .. }) => limits,
        other => panic!("expected an activated ability, got {other:?}"),
    }
}

fn cond(condition: &str) -> Option<ActCond> {
    limits_of(lower_with(condition, "[]")).cond
}

fn refused(condition: &str, modifiers: &str) {
    assert_eq!(
        lower_with(condition, modifiers).err().as_deref(),
        Some("shape:activation limits"),
        "{condition} {modifiers}"
    );
}

/// A count of the cards in exile `owner` owns, compared with `n`.
fn exile(owner: &str, cmp: &str, n: i64) -> String {
    format!(
        r#"{{"kind":"Compare","args":{{"left":{{"kind":"CountObjects","args":{{"kind":"Matching","args":{{"filter":{{"kind":"OwnedBy","args":{owner}}},"objects":{{"kind":"Zone","args":{{"filter":{{"kind":"Any"}},"kind":"Card","scope":{{"Shared":"Exile"}}}}}}}}}}}},"test":{{"kind":"Compare","args":{{"comparison":"{cmp}","value":{{"kind":"Constant","args":{n}}}}}}}}}}}"#
    )
}

/// A count of the lands `player` controls.
fn lands_of(player: &str) -> String {
    format!(
        r#"{{"kind":"CountObjects","args":{{"kind":"Zone","args":{{"filter":{{"kind":"AllOf","args":[{{"kind":"CardType","args":"Land"}},{{"kind":"ControlledBy","args":{player}}}]}},"kind":"Permanent","scope":{{"Shared":"Battlefield"}}}}}}}}"#
    )
}

/// Some opponent's lands compared by `cmp` with the activator's.
fn opponent_more(cmp: &str) -> String {
    let theirs = lands_of(r#"{"kind":"One","args":{"kind":"Bound","args":0}}"#);
    let mine = lands_of(YOU);
    format!(
        r#"{{"kind":"ExistsPlayer","args":{{"binding":0,"condition":{{"kind":"Compare","args":{{"left":{theirs},"test":{{"kind":"Compare","args":{{"comparison":"{cmp}","value":{mine}}}}}}}}},"players":{{"kind":"OpponentsOf","args":{{"kind":"AbilityController"}}}}}}}}"#
    )
}

/// The permanent the source is attached to passes `filter`.
fn host(filter: &str) -> String {
    format!(
        r#"{{"kind":"ObjectMatches","args":{{"filter":{filter},"object":{{"kind":"AttachedTo","args":{{"kind":"Source"}}}}}}}}"#
    )
}

const WHITE: &str = r#"{"kind":"Color","args":"White"}"#;
const UNTAPPED: &str = r#"{"kind":"Not","args":{"kind":"Tapped"}}"#;

/// One "no more times each turn than" modifier over a count of permanents.
fn max_count(filter: &str) -> String {
    format!(
        r#"[{{"kind":"ActivationRule","args":{{"MaxPerTurn":{{"kind":"CountObjects","args":{{"kind":"Zone","args":{{"filter":{filter},"kind":"Permanent","scope":{{"Shared":"Battlefield"}}}}}}}}}}}}]"#
    )
}

fn all_of(a: &str, b: &str) -> String {
    format!(r#"{{"kind":"AllOf","args":[{a},{b}]}}"#)
}

fn mine(f: &str) -> String {
    all_of(f, &format!(r#"{{"kind":"ControlledBy","args":{YOU}}}"#))
}

const OPPONENTS: &str = r#"{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}"#;
const SNOW: &str = r#"{"kind":"Supertype","args":"Snow"}"#;
const SWAMP: &str = r#"{"kind":"Subtype","args":"Swamp"}"#;

#[test]
fn owning_a_card_in_exile_lowers() {
    assert_eq!(cond(&exile(YOU, "GreaterOrEqual", 1)), Some(ActCond::ExileOwned(1)));
    assert_eq!(cond(&exile(YOU, "GreaterOrEqual", 3)), Some(ActCond::ExileOwned(3)));
    // An opponent's cards, none at all, or "fewer than" keep the refusal.
    refused(&exile(OPPONENTS, "GreaterOrEqual", 1), "[]");
    refused(&exile(YOU, "GreaterOrEqual", 0), "[]");
    refused(&exile(YOU, "Less", 2), "[]");
}

#[test]
fn an_opponent_with_more_lands_lowers() {
    let lands = Cond::OpponentHasMore(Measure::Count(Filter::Type(CardType::Land)));
    assert_eq!(cond(&opponent_more("Greater")), Some(ActCond::Opponent(lands)));
    // "At least as many" is no `OpponentHasMore`.
    assert!(lower_with(&opponent_more("GreaterOrEqual"), "[]").is_err());
}

#[test]
fn a_host_of_a_colour_lowers() {
    let white = ActCond::HostMatches(Filter::Colour(Colour::W));
    assert_eq!(
        cond(&host(&all_of(WHITE, UNTAPPED))),
        Some(ActCond::AllOf(vec![ActCond::HostUntapped, white.clone()]))
    );
    assert_eq!(cond(&host(WHITE)), Some(white));
    assert_eq!(cond(&host(UNTAPPED)), Some(ActCond::HostUntapped));
    let creature = r#"{"kind":"CardType","args":"Creature"}"#;
    assert_eq!(cond(&host(creature)), Some(ActCond::HostMatches(Filter::Type(CardType::Creature))));
    // A controller test or a leaf the test cannot read keeps the refusal.
    refused(&host(&mine(WHITE)), "[]");
    refused(&host(r#"{"kind":"Tapped"}"#), "[]");
}

#[test]
fn a_per_turn_maximum_that_is_a_count_lowers() {
    let snow_swamps = mine(&all_of(SNOW, SWAMP));
    let got = limits_of(lower_with("null", &max_count(&snow_swamps))).cond;
    let want = Filter::AllOf(vec![Filter::Supertype(Supertype::Snow), Filter::Subtype("Swamp".into())]);
    assert_eq!(got, Some(ActCond::MaxPerTurnCount(want)));
    // A count that does not name the activator's permanents, or a maximum
    // beside another condition, keeps the refusal.
    refused("null", &max_count(&all_of(SNOW, SWAMP)));
    refused(&exile(YOU, "GreaterOrEqual", 1), &max_count(&snow_swamps));
}
