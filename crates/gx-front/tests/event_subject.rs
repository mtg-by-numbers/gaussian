//! The object a trigger fired for (`ObjectRef::EventSubject`) read as a set
//! (CR 603.2, 608.2c): `One(EventSubject)` lowers to the one-member event
//! group (`ObjSet::EventGroup`), so a counter placement's recipients lower
//! and compile. Where the lowering asks for one reference — `ControllerOf`,
//! a property read, an `ObjectMatches` — the kind is still refused, because
//! `obj_ref` refuses it.
//!
//! The samples are written by hand in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::ability::{Ability, TriggerEvent};
use gx_front::ir::effect::{Counter, Effect};
use gx_front::ir::filter::{ObjRef, ObjSet, Zone};
use gx_front::ir::value::Value as Num;
use gx_front::json::{self, Value};
use gx_front::lower::{self, ability, filter, flow};
use gx_front::ogram::FaceRec;

fn json(s: &str) -> Value {
    json::parse(s.as_bytes()).expect("sample JSON parses")
}

/// The one-member event group as the parser writes it.
const SUBJECT: &str = r#"{"kind":"One","args":{"kind":"EventSubject"}}"#;

fn face(card_json: &str) -> FaceRec {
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
        card: json(card_json),
    }
}

/// A single-event enters trigger whose body puts one +1/+1 counter on the
/// recipients `recipients` names.
fn counter_card(recipients: &str) -> FaceRec {
    face(&format!(
        r#"{{
            "characteristics": {{
                "card_types": ["Enchantment"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{{"Generic": 2}}]
            }},
            "abilities": [{{
                "kind": "Triggered",
                "args": {{
                    "event": {{
                        "ZoneChange": {{
                            "from": null,
                            "to": "Battlefield",
                            "objects": {{
                                "kind": "AllOf",
                                "args": [
                                    {{"kind": "CardType", "args": "Creature"}},
                                    {{"kind": "ControlledBy",
                                      "args": {{"kind": "One",
                                                "args": {{"kind": "AbilityController"}}}}}}
                                ]
                            }}
                        }}
                    }},
                    "body": {{
                        "instructions": [{{
                            "kind": "Effect",
                            "args": {{
                                "operation": {{
                                    "kind": "PutCounters",
                                    "args": {{
                                        "placements": [{{
                                            "recipients": {{
                                                "kind": "Objects",
                                                "args": {recipients}
                                            }},
                                            "kind": {{"PowerToughness": [1, 1]}},
                                            "amount": {{"kind": "Constant", "args": 1}},
                                            "selection": null
                                        }}]
                                    }}
                                }}
                            }}
                        }}]
                    }}
                }}
            }}]
        }}"#
    ))
}

/// CR 603.2, 608.2c: the counter placement's recipients are the one object
/// the trigger fired for, read as a one-member event group.
#[test]
fn a_counter_on_the_event_subject_lowers_to_the_event_group() {
    let card = lower::lower(&counter_card(SUBJECT)).expect("the event subject lowers as a set");
    match &card.abilities[0] {
        Ability::Triggered { event, body } => {
            assert!(
                matches!(
                    event,
                    TriggerEvent::ZoneChange {
                        to: Zone::Battlefield,
                        ..
                    }
                ),
                "unexpected event: {event:?}"
            );
            assert_eq!(
                body.effects.as_slice(),
                &[Effect::AddCounters {
                    on: ObjSet::EventGroup,
                    counter: Counter::PlusOne,
                    count: Num::Fixed(1),
                }]
            );
        }
        other => panic!("unexpected ability: {other:?}"),
    }
}

/// The same event subject read as one reference keeps its kind refusal:
/// `obj_ref` refuses `EventSubject` (a controller is a player, not a set).
#[test]
fn a_controller_of_the_event_subject_is_still_refused() {
    let r = filter::player_ref(&json(
        r#"{"kind":"ControllerOf","args":{"kind":"EventSubject"}}"#,
    ));
    assert_eq!(r.err().as_deref(), Some("ObjectRef::EventSubject"));
}

/// An intervening-if over the event subject asks for one reference, so it
/// keeps its kind refusal too (event filters are out of scope here).
#[test]
fn an_object_matches_over_the_event_subject_is_still_refused() {
    let c = json(
        r#"{"kind":"ObjectMatches","args":{"object":{"kind":"EventSubject"},
            "filter":{"kind":"Any"}}}"#,
    );
    assert_eq!(
        flow::condition(&c).err().as_deref(),
        Some("ObjectRef::EventSubject")
    );
}

/// The set arm lowers only the bare reference: anything else `One` wraps
/// still goes through `obj_ref` and refuses by its kind.
#[test]
fn a_one_of_an_unknown_reference_still_refuses() {
    let r = ability::effect(&json(
        r#"{"kind":"Destroy","args":{"objects":{"kind":"One","args":{"kind":"EventSubjectX"}}}}"#,
    ));
    assert_eq!(r.err().as_deref(), Some("ObjectRef::EventSubjectX"));
    let source = filter::set(&json(r#"{"kind":"One","args":{"kind":"Source"}}"#));
    assert_eq!(source, Ok(ObjSet::One(ObjRef::Source)));
}
