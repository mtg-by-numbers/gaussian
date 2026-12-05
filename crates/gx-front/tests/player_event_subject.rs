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
