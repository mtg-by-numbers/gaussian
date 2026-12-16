//! The loses-the-game and phases-out events' lowering (#2991; CR 603.9,
//! 603.10b): `Player { event: LosesGame }` lowers to
//! `TriggerEvent::PlayerLoses` with its players, `Object { event: PhasesOut }`
//! to `TriggerEvent::PhasesOut` with its objects; an event that names objects
//! on the player event refuses by shape.

gx_alloc::install!();

use gx_front::ir::ability::{Ability, TriggerEvent};
use gx_front::ir::filter::{Filter, ObjRef, PlayerRef, PlayerSet};
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;

/// An enchantment whose one trigger waits for `event` and draws a card.
fn card(event: &str) -> FaceRec {
    let body = format!(
        r#"{{"characteristics":{{"card_types":["Enchantment"],"supertypes":[],"subtypes":[],"mana_cost":[{{"Generic":2}}]}},"abilities":[{{"kind":"Triggered","args":{{"event":{event},"body":{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"Draw","args":{{"amount":{{"kind":"Constant","args":1}},"players":{{"kind":"One","args":{{"kind":"AbilityController"}}}}}}}}}}}}]}}}}}}]}}"#
    );
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json::parse(body.as_bytes()).expect("card json"),
    }
}

const YOU: &str = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;
const OTHERS: &str = r#"{"kind":"OthersThan","args":{"kind":"AbilityController"}}"#;
const ALL: &str = r#"{"kind":"All"}"#;
const SOURCE: &str = r#"{"kind":"SameObject","args":{"kind":"Source"}}"#;

/// The lowered trigger event, or the refusal.
fn event(ev: &str) -> Result<TriggerEvent, String> {
    let c = lower::lower(&card(ev))?;
    match &c.abilities[..] {
        [Ability::Triggered { event, .. }] => Ok(event.clone()),
        other => panic!("one trigger expected, got {other:?}"),
    }
}

fn loses(players: &str, objects: &str) -> String {
    format!(r#"{{"Player":{{"event":"LosesGame","objects":{objects},"players":{players}}}}}"#)
}

/// CR 603.9: "whenever a player loses the game", "when you lose the game" and
/// the opponents' form lower with their players.
#[test]
fn a_player_losing_lowers_with_its_players() {
    assert_eq!(
        event(&loses(ALL, "null")),
        Ok(TriggerEvent::PlayerLoses(PlayerSet::All))
    );
    assert_eq!(
        event(&loses(YOU, "null")),
        Ok(TriggerEvent::PlayerLoses(PlayerSet::One(PlayerRef::You)))
    );
    assert_eq!(
        event(&loses(OTHERS, "null")),
        Ok(TriggerEvent::PlayerLoses(PlayerSet::Opponents(
            PlayerRef::You
        )))
    );
}

/// An object on the player event refuses by shape, never dropped.
#[test]
fn a_loss_that_names_objects_refuses() {
    let err = event(&loses(ALL, SOURCE)).expect_err("refused");
    assert!(err.contains("player event objects"), "{err}");
}

/// CR 603.10b: "when this phases out" lowers to a phases-out event about the
/// source itself.
#[test]
fn this_phasing_out_lowers_to_the_source() {
    let ev = format!(r#"{{"Object":{{"event":"PhasesOut","objects":{SOURCE}}}}}"#);
    assert_eq!(
        event(&ev),
        Ok(TriggerEvent::PhasesOut(Filter::SameObject(ObjRef::Source)))
    );
}

/// CR 702.26a, 702.26c, 603.10: "when this phases in" lowers to a phases-in
/// event about the source itself.
#[test]
fn this_phasing_in_lowers_to_the_source() {
    let ev = format!(r#"{{"Object":{{"event":"PhasesIn","objects":{SOURCE}}}}}"#);
    assert_eq!(
        event(&ev),
        Ok(TriggerEvent::PhasesIn(Filter::SameObject(ObjRef::Source)))
    );
}
