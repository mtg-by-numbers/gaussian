//! The players family's lowering (`gx_front::lower::players`): a `ForEachPlayer` instruction to
//! `Effect::ForEachPlayer` over the seats the engine's loop takes (CR 608.2c, 101.4, 102.3), the
//! loop's player as `PlayerRef::Bound`, and every other player set or reference refused by
//! name. The players family edits this file alone.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::{ability, players};
use gx_ir::ability::Ability;
use gx_ir::effect::Effect;
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_ir::players::Seats;
use gx_ir::value::Value as Num;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn refusal<T>(r: Result<T, String>) -> String {
    r.err().unwrap_or_default()
}

const YOU: &str = r#"{"kind":"AbilityController"}"#;

/// Whether the player bound as `b` is another than the event's.
fn not_the_events_player(b: u8) -> gx_ir::flow::Cond {
    use gx_ir::flow::Cond;
    Cond::Not(Box::new(Cond::SamePlayer(
        PlayerRef::Bound(b),
        PlayerRef::EventSubject,
    )))
}

/// "Each of `set` loses 2 life": a spell with one loop, the loop's player bound as 0.
fn spell(set: &str, extra: &str) -> Value {
    json(&format!(
        r#"{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[]}},
        "body":{{"instructions":[{{"kind":"ForEachPlayer","args":{{"binding":0,
          "in_chosen_direction":false,"players":{set},{extra}
          "body":{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"LoseLife",
            "args":{{"amount":{{"kind":"Constant","args":2}},
            "players":{{"kind":"One","args":{{"kind":"Bound","args":0}}}}}}}},"result":4294967295}}}}]}}}}}}]}}}}}}"#
    ))
}

fn lowered(set: &str) -> Result<(Seats, Vec<Effect>), String> {
    let Ok(Ability::Spell(b)) = ability::ability(&spell(set, r#""starting_with":null,"#)) else {
        return Err(refusal(ability::ability(&spell(
            set,
            r#""starting_with":null,"#,
        ))));
    };
    match b.effects.as_slice() {
        [Effect::ForEachPlayer(x)] => Ok((x.seats, x.body.clone())),
        other => panic!("{other:?}"),
    }
}

/// CR 608.2c: the body's bound player is the loop's, and the loop visits every player.
#[test]
fn every_player_loops_with_a_bound_body() {
    let (seats, body) = lowered(r#"{"kind":"All"}"#).unwrap();
    assert_eq!(seats, Seats::All);
    assert_eq!(
        body,
        [Effect::LoseLife(
            PlayerSet::One(PlayerRef::Bound(0)),
            Num::Fixed(2)
        )]
    );
}

/// CR 102.2, 102.3: each opponent, and each player other than the controller (every other
/// seat in a free-for-all game), are the opponents.
#[test]
fn opponents_and_others_are_the_opponents() {
    for kind in ["OpponentsOf", "OthersThan"] {
        let set = format!(r#"{{"kind":"{kind}","args":{YOU}}}"#);
        assert_eq!(lowered(&set).unwrap().0, Seats::Opponents, "{kind}");
    }
}

/// A union has every seat any member has; an intersection only the seats every member has.
#[test]
fn unions_and_intersections_reduce() {
    let all = r#"{"kind":"All"}"#;
    let opp = format!(r#"{{"kind":"OpponentsOf","args":{YOU}}}"#);
    let case = |kind: &str, a: &str, b: &str| {
        lowered(&format!(r#"{{"kind":"{kind}","args":[{a},{b}]}}"#)).map(|x| x.0)
    };
    assert_eq!(case("Union", all, &opp), Ok(Seats::All));
    assert_eq!(case("Union", &opp, &opp), Ok(Seats::Opponents));
    assert_eq!(case("Intersection", all, &opp), Ok(Seats::Opponents));
    assert_eq!(case("Intersection", all, all), Ok(Seats::All));
    assert_eq!(
        lowered(r#"{"kind":"Union","args":[]}"#),
        Err("shape:player set Union".into())
    );
}

/// Every set the loop cannot express is refused by its kind, so its count is the census's.
#[test]
fn other_sets_are_refused_by_kind() {
    // The condition of a set is read by itself, so what it can't read is named.
    let matching = r#"{"kind":"Matching","args":{"binding":0,"condition":{"kind":"Not"}}}"#;
    assert_eq!(lowered(matching), Err("Condition::?".into()));
    let others = r#"{"kind":"OthersThan","args":{"kind":"EventSubject"}}"#;
    // CR 102.3: everyone but the event's player, asked in the loop; not in a union.
    let (seats, body) = lowered(others).expect("lowers");
    assert_eq!(seats, Seats::All);
    let [Effect::If { cond, .. }] = body.as_slice() else {
        panic!("{body:?}")
    };
    assert_eq!(*cond, not_the_events_player(0));
    let target = r#"{"kind":"OthersThan","args":{"kind":"EnchantedPlayer"}}"#;
    assert_eq!(lowered(target), Err("shape:player set OthersThan".into()));
    let mixed = format!(r#"{{"kind":"Union","args":[{{"kind":"All"}},{matching}]}}"#);
    assert_eq!(lowered(&mixed), Err("shape:player set Matching".into()));
}

/// CR 608.2c: a loop over one named player is that player's steps, in their place.
#[test]
fn a_loop_over_one_player_is_that_players_steps() {
    let one = format!(r#"{{"kind":"One","args":{YOU}}}"#);
    let Ok(Ability::Spell(b)) = ability::ability(&spell(&one, r#""starting_with":null,"#)) else {
        panic!("lowers");
    };
    let two = Effect::LoseLife(PlayerSet::One(PlayerRef::You), Num::Fixed(2));
    assert_eq!(b.effects, [two]);
}

/// CR 608.2c: the opponents with enough poison are the loop over all of them with
/// its body under the test.
#[test]
fn opponents_with_poison_are_tested_in_the_loop() {
    let set = format!(
        r#"{{"kind":"Intersection","args":[{{"kind":"OpponentsOf","args":{YOU}}},
        {{"kind":"Matching","args":{{"binding":0,"condition":{{"kind":"Compare","args":{{
          "left":{{"kind":"CountCounters","args":{{"information":"CurrentOrLastKnown",
            "kind":{{"Named":"PoisonCounter"}},"recipients":{{"kind":"Players",
            "args":{{"kind":"One","args":{{"kind":"Bound","args":0}}}}}}}}}},
          "test":{{"kind":"Compare","args":{{"comparison":"GreaterOrEqual",
            "value":{{"kind":"Constant","args":3}}}}}}}}}}}}}}]}}"#
    );
    let (seats, body) = lowered(&set).unwrap();
    assert_eq!(seats, Seats::Opponents);
    assert!(matches!(&body[..], [Effect::If { then, otherwise, .. }]
        if matches!(then[..], [Effect::LoseLife(..)]) && otherwise.is_empty()));
}

/// A loop starts at the active player (CR 101.4) or with the controller, "starting with you"
/// (CR 701.38a); any other first player, and a chosen direction, is refused.
#[test]
fn a_named_start_or_direction_is_refused() {
    let a = spell(r#"{"kind":"All"}"#, &format!(r#""starting_with":{YOU},"#));
    assert_eq!(refusal(ability::ability(&a)), "");
    let a = spell(
        r#"{"kind":"All"}"#,
        r#""starting_with":{"kind":"EventSubject"},"#,
    );
    assert_eq!(
        refusal(ability::ability(&a)),
        "shape:for each starting player"
    );
    let a = json(
        r#"{"kind":"Spell","args":{"announcement":{"modes":null,"targets":[]},
        "body":{"instructions":[{"kind":"ForEachPlayer","args":{"binding":0,
          "in_chosen_direction":true,"players":{"kind":"All"},"starting_with":null,
          "body":{"instructions":[]}}}]}}}"#,
    );
    assert_eq!(refusal(ability::ability(&a)), "shape:for each direction");
}

/// An empty or unreadable binding is refused, not guessed.
#[test]
fn a_bad_binding_is_refused() {
    let a = json(
        r#"{"kind":"Spell","args":{"announcement":{"modes":null,"targets":[]},
        "body":{"instructions":[{"kind":"ForEachPlayer","args":{"binding":-1,
          "in_chosen_direction":false,"players":{"kind":"All"},"starting_with":null,
          "body":{"instructions":[]}}}]}}}"#,
    );
    assert_eq!(refusal(ability::ability(&a)), "shape:for each binding");
}

/// A player an effect "affected" has no referent here (CR 608.2c): refused by name.
#[test]
fn an_affected_player_is_refused() {
    let p = json(r#"{"kind":"Affected","args":0}"#);
    assert_eq!(
        refusal(players::player(&p).expect("the family takes it")),
        "shape:affected player"
    );
    let b = json(r#"{"kind":"Bound","args":3}"#);
    assert_eq!(players::player(&b), Some(Ok(PlayerRef::Bound(3))));
    let other = json(r#"{"kind":"Performer"}"#);
    assert!(players::player(&other).is_none());
}

/// An instruction of another kind is not the family's.
#[test]
fn other_instructions_are_left_alone() {
    let i = json(r#"{"kind":"ForEachObject","args":{}}"#);
    assert!(players::instruction(&i).is_none());
}

/// "Each of `set` loses `amount` life" as one operation, lowered.
fn act(name: &str, set: &str, amount: &str) -> Result<Vec<Effect>, String> {
    let a = json(&format!(
        r#"{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[]}},
        "body":{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"{name}",
          "args":{{"amount":{amount},"players":{set}}}}},"result":4294967295}}}}]}}}}}}"#
    ));
    match ability::ability(&a) {
        Ok(Ability::Spell(b)) => Ok(b.effects),
        Ok(other) => panic!("{other:?}"),
        Err(e) => Err(e),
    }
}

const OWN_LIFE: &str =
    r#"{"kind":"PlayerNumber","args":{"number":"Life","player":{"kind":"Acting"}}}"#;

/// CR 608.2c, 608.2h: "each opponent loses life equal to their life total" is a loop over the
/// opponents, and the number read is the loop's player's own.
#[test]
fn an_amount_of_the_acting_player_is_read_for_each_player() {
    let opponents = format!(r#"{{"kind":"OpponentsOf","args":{YOU}}}"#);
    for (set, seats) in [
        (r#"{"kind":"All"}"#, Seats::All),
        (&opponents, Seats::Opponents),
    ] {
        let e = act("LoseLife", set, OWN_LIFE).unwrap();
        let [Effect::ForEachPlayer(x)] = &e[..] else {
            panic!("{e:?}")
        };
        let me = PlayerRef::Bound(x.binding);
        assert_eq!(x.seats, seats);
        assert_eq!(
            x.body,
            [Effect::LoseLife(
                PlayerSet::One(me),
                Num::Expr(Box::new(gx_ir::arith::Expr::Life(me)))
            )]
        );
    }
}

/// CR 608.2h: every amount is found before anyone acts, and the loop finds each as it comes to
/// the player. An amount that also reads another player's number stays refused.
#[test]
fn an_amount_that_reads_other_players_too_is_refused() {
    let opponents = format!(r#"{{"kind":"OpponentsOf","args":{YOU}}}"#);
    for other in [
        r#"{"kind":"AmongPlayers","args":{"aggregation":"Minimum","number":"Life","players":{"kind":"All"}}}"#.to_owned(),
        format!(r#"{{"kind":"PlayerNumber","args":{{"number":"Life","player":{YOU}}}}}"#),
    ] {
        let both = format!(r#"{{"kind":"Subtract","args":[{OWN_LIFE},{other}]}}"#);
        assert!(act("LoseLife", &opponents, &both).is_err(), "{other}");
    }
}

/// "Any player may pay {2}. If a player does, you lose 1 life" (`tail` follows the payment).
fn any_may_pay(set: &str, tail: &str) -> Result<Vec<Effect>, String> {
    offered(set, tail, 1, "null")
}

/// The same with the offer made `times` times and `declined` as the price of declining it.
fn offered(set: &str, tail: &str, times: u8, declined: &str) -> Result<Vec<Effect>, String> {
    ability::ability(&json(&format!(
        r#"{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[]}},
        "body":{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"BatchOptionalPayments",
          "args":{{"binding":3,"cost":{{"parts":[{{"Mana":[{{"Generic":2}}]}}]}},"declined":{declined},
          "opportunities":{{"kind":"Constant","args":{times}}},"players":{set}}}}},"result":0}}}},{tail}
          {{"kind":"If","args":{{"condition":{{"kind":"PaymentChosen","args":0}},"otherwise":null,
          "then":{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"LoseLife",
            "args":{{"amount":{{"kind":"Constant","args":1}},
            "players":{{"kind":"One","args":{YOU}}}}}}},"result":4294967295}}}}]}}}}}}]}}}}}}"#
    )))
    .map(|a| match a {
        Ability::Spell(b) => b.effects,
        other => panic!("{other:?}"),
    })
}

/// CR 101.4, 118.12, 608.2d: each player is asked once in turn order, also after one has paid, and
/// the later step reads one number. A second payment, whose number would be another, refuses, and
/// so do an offer made twice and one with a price for declining.
#[test]
fn any_player_may_pay_is_a_loop_that_asks_every_player_once() {
    use gx_ir::flow::Cond;
    let all = r#"{"kind":"All"}"#;
    let v = any_may_pay(all, "").expect("lowers");
    let [Effect::BindValue(0, Num::Fixed(0)), Effect::ForEachPlayer(x), Effect::If { cond, .. }] =
        v.as_slice()
    else {
        panic!("{v:?}")
    };
    assert_eq!(x.seats, Seats::All);
    let Cond::Compare(Num::Bound(0), ..) = cond else {
        panic!("{cond:?}")
    };
    let [Effect::PayBy(p), Effect::If { then: paid, .. }] = x.body.as_slice()
    else {
        panic!("{:?}", x.body)
    };
    assert_eq!(p.payer, PlayerRef::Bound(x.binding));
    assert_eq!(paid.as_slice(), [Effect::BindValue(0, Num::Fixed(1))]);

    let again = r#"{"kind":"Effect","args":{"operation":{"kind":"PayCost","args":{"cost":
        {"parts":[{"Mana":[{"Generic":1}]}]},"optional":true,"player":{"kind":"AbilityController"}}},
        "result":1}},"#;
    assert_eq!(refusal(any_may_pay(all, again)), "Operation::BatchOptionalPayments");
    let twice = offered(all, "", 2, "null");
    assert_eq!(refusal(twice), "Operation::BatchOptionalPayments");
    let price = r#"{"kind":"Draw","args":{}}"#;
    assert!(offered(all, "", 1, price).is_err());
    let others = r#"{"kind":"OthersThan","args":{"kind":"EventSubject"}}"#;
    let v = any_may_pay(others, "").expect("lowers");
    let [_, Effect::ForEachPlayer(x), _] = v.as_slice() else {
        panic!("{v:?}")
    };
    let [Effect::If { cond, .. }] = x.body.as_slice() else {
        panic!("{:?}", x.body)
    };
    assert_eq!(*cond, not_the_events_player(x.binding));
}
