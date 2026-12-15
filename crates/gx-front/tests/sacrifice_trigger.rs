//! The sacrifice event's lowering (#2416; CR 701.21a, 603.2): `Player { event:
//! Sacrifices }` lowers to `TriggerEvent::Sacrifices` with its players and the
//! objects the sacrificed permanent must pass; an event that names no objects
//! refuses, never lowered as "any permanent".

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
const SOURCE: &str = r#"{"kind":"SameObject","args":{"kind":"Source"}}"#;

/// The lowered trigger event, or the refusal.
fn event(ev: &str) -> Result<TriggerEvent, String> {
    let c = lower::lower(&card(ev))?;
    match &c.abilities[..] {
        [Ability::Triggered { event, .. }] => Ok(event.clone()),
        other => panic!("one trigger expected, got {other:?}"),
    }
}

fn sacrifices(players: &str, objects: &str) -> String {
    format!(r#"{{"Player":{{"event":"Sacrifices","objects":{objects},"players":{players}}}}}"#)
}

/// CR 701.21a: "whenever you sacrifice this" and the opponents' form lower
/// with their players and objects.
#[test]
fn a_sacrifice_lowers_with_its_players_and_objects() {
    assert_eq!(
        event(&sacrifices(YOU, SOURCE)),
        Ok(TriggerEvent::Sacrifices {
            players: PlayerSet::One(PlayerRef::You),
            objects: Filter::SameObject(ObjRef::Source),
        })
    );
    assert_eq!(
        event(&sacrifices(OTHERS, SOURCE)),
        Ok(TriggerEvent::Sacrifices {
            players: PlayerSet::Opponents(PlayerRef::You),
            objects: Filter::SameObject(ObjRef::Source),
        })
    );
}

/// A sacrifice that names no objects refuses by shape, never dropped.
#[test]
fn a_sacrifice_that_names_no_objects_refuses() {
    assert!(event(&sacrifices(YOU, "null")).is_err());
}
