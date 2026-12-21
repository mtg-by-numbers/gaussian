//! Front-end lowering of "at the beginning of [a player's] first upkeep"
//! (`EventSpec::FirstEachGame`, CR 503.1, 603.2; #6647): the upkeep of named
//! players wrapped as each one's own first, and the shapes it refuses: the
//! first upkeep over every player (the first of the game, another count) and
//! a first occurrence of any other event.

gx_alloc::install!();

use gx_front::ir::ability::{Step, TriggerEvent};
use gx_front::ir::filter::{PlayerRef, PlayerSet};
use gx_front::json::parse;
use gx_front::lower::ability::trigger_event;

fn ev(s: &str) -> Result<TriggerEvent, String> {
    let v = parse(s.as_bytes()).expect("sample JSON parses");
    trigger_event(&v)
}

const YOU: &str = r#"{"args":{"kind":"AbilityController"},"kind":"One"}"#;

/// `{"FirstEachGame":{"Turn":{...}}}` at a point of the turn, for a player set.
fn first(players: &str, point: &str) -> String {
    format!(r#"{{"FirstEachGame":{{"Turn":{{"players":{players},"point":"{point}"}}}}}}"#)
}

fn upkeep(players: PlayerSet) -> TriggerEvent {
    TriggerEvent::Step {
        step: Step::Upkeep,
        players,
    }
}

/// CR 503.1, 603.2: "at the beginning of your first upkeep" is the wrapper
/// around your upkeep.
#[test]
fn your_first_upkeep_lowers_to_the_wrapper_around_your_upkeep() {
    let you = PlayerSet::One(PlayerRef::You);
    assert_eq!(
        ev(&first(YOU, "UpkeepBegins")),
        Ok(TriggerEvent::FirstEachGame(Box::new(upkeep(you))))
    );
    // The plain upkeep is the same event without the wrapper.
    let plain = format!(r#"{{"Turn":{{"players":{YOU},"point":"UpkeepBegins"}}}}"#);
    assert_eq!(ev(&plain), Ok(upkeep(you)));
}

/// "The first upkeep" over every player is the first upkeep of the game, which
/// one player has and the others do not: refused by name, never read as each
/// player's own first.
#[test]
fn the_first_upkeep_of_the_game_refuses_by_name() {
    let all = r#"{"kind":"All"}"#;
    assert_eq!(
        ev(&first(all, "UpkeepBegins")),
        Err("shape:first each game all players".to_string())
    );
}

/// Only an upkeep is read: the first of another step refuses.
#[test]
fn a_first_end_step_refuses() {
    assert_eq!(
        ev(&first(YOU, "EndStepBegins")),
        Err("shape:first each game".to_string())
    );
}
