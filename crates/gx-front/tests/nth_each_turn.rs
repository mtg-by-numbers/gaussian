//! Front-end lowering of "the first time each turn" and "the Nth time each
//! turn" (`EventSpec::FirstEachTurn`, `EventSpec::NthEachTurn`, CR 603.2): the
//! player event it wraps plus its count, and the shapes it refuses — an event
//! whose occurrences the engine does not count per card or per gain, a player
//! set other than "you", and a count that is not an equal-to.

gx_alloc::install!();

use gx_front::ir::ability::TriggerEvent;
use gx_front::ir::filter::{PlayerRef, PlayerSet};
use gx_front::json::parse;
use gx_front::lower::ability::trigger_event;

fn ev(s: &str) -> Result<TriggerEvent, String> {
    let v = parse(s.as_bytes()).expect("sample JSON parses");
    trigger_event(&v)
}

/// The release's "you draw a card".
const DRAWS_YOU: &str = r#"{"Player":{"event":"Draws","objects":null,
    "players":{"args":{"kind":"AbilityController"},"kind":"One"}}}"#;

/// The release's "you gain life".
const GAINS_YOU: &str = r#"{"Player":{"event":"GainsLife","objects":null,
    "players":{"args":{"kind":"AbilityController"},"kind":"One"}}}"#;

/// `{"NthEachTurn":{...}}` with `test` the release's `Compare` node.
fn nth(event: &str, comparison: &str, value: &str) -> String {
    format!(
        r#"{{"NthEachTurn":{{"event":{event},"test":{{"args":{{"comparison":"{comparison}",
            "value":{{"args":{value},"kind":"Constant"}}}},"kind":"Compare"}}}}}}"#
    )
}

/// CR 603.2: "whenever you draw your second card each turn" is the draw event
/// with a count of two.
#[test]
fn a_second_draw_each_turn_lowers() {
    assert_eq!(
        ev(&nth(DRAWS_YOU, "Equal", "2")),
        Ok(TriggerEvent::NthEachTurn(
            Box::new(TriggerEvent::Draws(PlayerSet::One(PlayerRef::You))),
            2
        ))
    );
}

/// CR 603.2, 119.9: "whenever you gain life for the first time each turn" is
/// the gain event with a count of one.
#[test]
fn a_first_life_gain_each_turn_lowers() {
    assert_eq!(
        ev(&format!(r#"{{"FirstEachTurn":{GAINS_YOU}}}"#)),
        Ok(TriggerEvent::NthEachTurn(
            Box::new(TriggerEvent::GainsLife(PlayerSet::One(PlayerRef::You))),
            1
        ))
    );
}

/// CR 603.2: "whenever you cast your second spell each turn" and "whenever a
/// player casts their second spell each turn" lower with an unfiltered spell
/// filter; a filtered spell cast (which the seat's cast tally cannot count
/// separately) and an uncounted event still refuse.
#[test]
fn cast_nth_each_turn_lowers_unfiltered_and_refuses_filtered_or_other() {
    let cast_you = r#"{"Spell":{"event":"Cast","players":{"args":{"kind":"AbilityController"},"kind":"One"},
        "spells":{"kind":"Any"}}}"#;
    assert_eq!(
        ev(&nth(cast_you, "Equal", "2")),
        Ok(TriggerEvent::NthEachTurn(
            Box::new(TriggerEvent::Cast {
                players: PlayerSet::One(PlayerRef::You),
                spells: gx_front::ir::filter::Filter::Any,
            }),
            2
        ))
    );
    let cast_all = r#"{"Spell":{"event":"Cast","players":{"kind":"All"},
        "spells":{"kind":"Any"}}}"#;
    assert_eq!(
        ev(&nth(cast_all, "Equal", "2")),
        Ok(TriggerEvent::NthEachTurn(
            Box::new(TriggerEvent::Cast {
                players: PlayerSet::All,
                spells: gx_front::ir::filter::Filter::Any,
            }),
            2
        ))
    );
    let cast_creature = r#"{"Spell":{"event":"Cast","players":{"args":{"kind":"AbilityController"},"kind":"One"},
        "spells":{"args":"Creature","kind":"CardType"}}}"#;
    assert_eq!(
        ev(&nth(cast_creature, "Equal", "2")),
        Err("shape:nth each turn".to_owned())
    );
    let attacks = r#"{"Object":{"event":"Attacks","objects":{"args":{"kind":"Source"},"kind":"SameObject"}}}"#;
    assert_eq!(
        ev(&format!(r#"{{"FirstEachTurn":{attacks}}}"#)),
        Err("shape:nth each turn".to_owned())
    );
}

/// CR 603.2: the tally is the ability controller's, so another player's draw
/// is not "the second card you draw".
#[test]
fn another_players_event_refuses() {
    let every = r#"{"Player":{"event":"Draws","objects":null,"players":{"kind":"All"}}}"#;
    assert_eq!(
        ev(&nth(every, "Equal", "2")),
        Err("shape:nth each turn".to_owned())
    );
}

/// CR 603.2: only "equal to" is a count of occurrences; "the third or later"
/// is not the Nth time.
#[test]
fn a_non_equal_test_refuses() {
    assert_eq!(
        ev(&nth(DRAWS_YOU, "GreaterThanOrEqual", "2")),
        Err("shape:nth each turn test".to_owned())
    );
    assert_eq!(
        ev(&nth(DRAWS_YOU, "Equal", "0")),
        Err("shape:nth each turn count".to_owned())
    );
}
