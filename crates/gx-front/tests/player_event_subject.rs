//! The player a trigger's event names (`PlayerRef::EventSubject`, CR 603.2,
//! 603.7c): the parser's `{"kind":"EventSubject"}` lowers wherever a
//! `PlayerRef` is read, so "that player discards a card" and "that player
//! loses 1 life" lower to `PlayerSet::One(PlayerRef::EventSubject)`.
//!
//! The samples are written by hand in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::discard::Discard;
use gx_front::ir::effect::Effect;
use gx_front::ir::filter::{PlayerRef, PlayerSet};
use gx_front::ir::value::Value as Num;
use gx_front::json::{Value, parse};
use gx_front::lower::ability;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// "That player discards a card" as one instruction's operation.
#[test]
fn a_discard_by_the_events_player_lowers() {
    let op = json(
        r#"{"kind":"Discard","args":{"amount":{"kind":"Constant","args":1},
        "players":{"kind":"One","args":{"kind":"EventSubject"}},"random":false}}"#,
    );
    let d = match ability::effect(&op).expect("the discard lowers") {
        Effect::Discard(d) => *d,
        other => panic!("not a discard: {other:?}"),
    };
    let Discard::Cards { players, .. } = d else {
        panic!("not a discard of a number of cards");
    };
    assert_eq!(players, PlayerSet::One(PlayerRef::EventSubject));
}

/// "That player loses 1 life" as one instruction's operation.
#[test]
fn a_lose_life_by_the_events_player_lowers() {
    let op = json(
        r#"{"kind":"LoseLife","args":{"amount":{"kind":"Constant","args":1},
        "players":{"kind":"One","args":{"kind":"EventSubject"}}}}"#,
    );
    assert_eq!(
        ability::effect(&op).expect("the loss lowers"),
        Effect::LoseLife(PlayerSet::One(PlayerRef::EventSubject), Num::Fixed(1))
    );
}

/// "Each opponent discards a card, and those who can't lose 3 life": a discard at random is not
/// read as one of the player's choice (CR 701.9b); it is refused by name.
#[test]
fn a_random_discard_by_each_player_is_refused_where_those_who_cant_are_kept() {
    let body = |random: &str| {
        json(&format!(
            r#"{{"instructions":[{{"kind":"ForEachPlayer","args":{{"binding":0,"starting_with":null,
            "in_chosen_direction":false,
            "players":{{"kind":"OpponentsOf","args":{{"kind":"AbilityController"}}}},
            "body":{{"instructions":[{{"kind":"Effect","args":{{"result":0,"operation":{{"kind":"PayCost",
            "args":{{"optional":false,"player":{{"kind":"Bound","args":0}},"cost":{{"parts":[{{"Discard":
            {{"count":{{"kind":"Constant","args":1}},"filter":{{"kind":"Any"}},"random":{random}}}}}]}}}}}}}}}}]}}}}}},
            {{"kind":"Effect","args":{{"result":1,"operation":{{"kind":"LoseLife","args":{{
            "amount":{{"kind":"Constant","args":3}},"players":{{"kind":"Intersection","args":[
            {{"kind":"OpponentsOf","args":{{"kind":"AbilityController"}}}},
            {{"kind":"Matching","args":{{"binding":0,"condition":{{"kind":"Not","args":{{"kind":"PlayerTook",
            "args":{{"player":{{"kind":"Bound","args":0}},"result":0}}}}}}}}}}]}}}}}}}}}}]}}"#
        ))
    };
    let lower = |random| ability::body(Some(&body(random)), Vec::new());
    lower("false").expect("a discard of the player's choice lowers");
    assert_eq!(
        lower("true").unwrap_err(),
        "shape:each player discards at random"
    );
}

/// CR 118.12: "each player may draw a card; [those] who do" are the players who chose to. An operation on each
/// player "who drew a card this way" asks for the card, and the release writes both alike: it is refused.
#[test]
fn those_who_do_draw_are_kept_and_those_who_drew_are_refused() {
    let one = r#"{"kind":"One","args":{"kind":"Bound","args":0}}"#;
    let who = r#"{"kind":"Matching","args":{"binding":0,"condition":{"kind":"PlayerTook","args":
        {"player":{"kind":"Bound","args":0},"result":0}}}}"#;
    let gain = |players: &str| {
        format!(
            r#"{{"kind":"Effect","args":{{"result":1,"operation":{{"kind":"GainLife","args":
            {{"amount":{{"kind":"Constant","args":1}},"players":{players}}}}}}}}}"#
        )
    };
    let each = |players: &str, step: &str| {
        format!(
            r#"{{"kind":"ForEachPlayer","args":{{"binding":0,"starting_with":null,"in_chosen_direction":false,
            "players":{players},"body":{{"instructions":[{step}]}}}}}}"#
        )
    };
    let may = format!(
        r#"{{"kind":"Optional","args":{{"decider":{{"kind":"Bound","args":0}},"body":{{"instructions":[
        {{"kind":"Effect","args":{{"result":0,"operation":{{"kind":"Draw","args":
        {{"amount":{{"kind":"Constant","args":1}},"players":{one}}}}}}}}}]}}}}}}"#
    );
    let asks = each(r#"{"kind":"All"}"#, &may);
    let lower = |then: String| {
        let text = format!(r#"{{"instructions":[{asks},{then}]}}"#);
        ability::body(Some(&json(&text)), Vec::new()).map(|b| b.effects)
    };
    let kept = lower(each(who, &gain(one))).expect("those who do");
    assert_eq!(kept.len(), 3, "asked, then the draws, then the rest: {kept:?}");
    let Effect::ForEachPlayer(first) = &kept[0] else {
        panic!("a loop: {kept:?}")
    };
    assert!(
        matches!(&first.body[..], [Effect::If { cond: gx_ir::flow::Cond::Can(_), .. }]),
        "a player who can't draw is not asked (CR 121.3): {first:?}"
    );
    assert!(lower(gain(who)).is_err(), "those who drew a card");
}
