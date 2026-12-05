//! The discard family (`gx_front::lower::discard`): a player discarding cards
//! as an instruction lowers to `Effect::Discard` (CR 701.9a, 701.9b). The
//! discard family edits this file alone.
//!
//! The samples are written by hand in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::discard::Discard;
use gx_front::ir::effect::Effect;
use gx_front::ir::filter::{PlayerRef, PlayerSet};
use gx_front::ir::value::Value as Num;
use gx_front::json::{Value, parse};
use gx_front::lower::{ability, discard, families};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

const YOU: &str = r#"{"args":{"kind":"AbilityController"},"kind":"One"}"#;

fn op(amount: &str, players: &str, random: bool) -> Value {
    json(&format!(
        r#"{{"kind":"Discard","args":{{"amount":{amount},"players":{players},"random":{random}}}}}"#
    ))
}

fn lowered(v: &Value) -> Discard {
    match ability::effect(v) {
        Ok(Effect::Discard(d)) => *d,
        other => panic!("not a discard effect: {other:?}"),
    }
}

#[test]
fn discard_registers_its_kinds() {
    assert!(discard::KINDS.contains(&"Operation::Discard"));
    assert_eq!(discard::VERSION, "discard/1");
    let f = families::ALL
        .iter()
        .find(|f| f.name == "discard")
        .expect("the family is registered");
    assert!(f.kinds.contains(&"Operation::Discard"));
    assert_eq!(f.version, "discard/1");
}

/// CR 701.9a: "you discard two cards".
#[test]
fn a_constant_count_for_you_lowers() {
    let d = lowered(&op(r#"{"args":2,"kind":"Constant"}"#, YOU, false));
    assert_eq!(
        d,
        Discard::Cards {
            players: PlayerSet::One(PlayerRef::You),
            count: Num::Fixed(2),
            random: false,
        }
    );
}

/// CR 701.9a: a target player and each opponent discard.
#[test]
fn a_target_player_and_the_opponents_lower() {
    let target = r#"{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"}"#;
    let Discard::Cards { players, .. } =
        lowered(&op(r#"{"args":1,"kind":"Constant"}"#, target, false))
    else {
        panic!("not a discard of a number of cards")
    };
    assert_eq!(players, PlayerSet::One(PlayerRef::Target(0)));
    let opps = r#"{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"}"#;
    let Discard::Cards { players, .. } =
        lowered(&op(r#"{"args":1,"kind":"Constant"}"#, opps, false))
    else {
        panic!("not a discard of a number of cards")
    };
    assert_eq!(players, PlayerSet::Opponents(PlayerRef::You));
}

/// CR 701.9a, 101.3: "discard your hand" is the count of the cards in that hand.
#[test]
fn discard_your_hand_lowers_as_a_count_of_the_hand() {
    let hand = format!(
        r#"{{"args":{{"args":{{"filter":{{"kind":"Any"}},"kind":"Card","scope":{{"Players":{{"players":{YOU},"zone":"Hand"}}}}}},"kind":"Zone"}},"kind":"CountObjects"}}"#
    );
    let Discard::Cards { count, .. } = lowered(&op(&hand, YOU, false)) else {
        panic!("not a discard of a number of cards")
    };
    assert!(matches!(count, Num::Count(_)), "{count:?}");
}

/// A count of X is the announced X (CR 107.3).
#[test]
fn x_lowers() {
    let Discard::Cards { count, .. } = lowered(&op(r#"{"kind":"AnnouncedX"}"#, YOU, false)) else {
        panic!("not a discard of a number of cards")
    };
    assert_eq!(count, Num::X);
}

/// CR 701.9b: a discard at random refuses by name (the engine cannot draw
/// from the chance source at that op yet); a player the shared lowering
/// refuses stays refused.
#[test]
fn a_random_discard_and_an_unknown_player_refuse() {
    let r = ability::effect(&op(r#"{"args":1,"kind":"Constant"}"#, YOU, true));
    assert_eq!(r.err().as_deref(), Some("shape:discard random"));
    let r = ability::effect(&op(
        r#"{"args":1,"kind":"Constant"}"#,
        r#"{"args":{"kind":"Affected"},"kind":"One"}"#,
        false,
    ));
    assert_eq!(r.err().as_deref(), Some("shape:affected player"));
}
