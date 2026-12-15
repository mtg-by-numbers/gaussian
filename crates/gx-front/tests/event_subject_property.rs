//! A property read on the event subject (CR 603.2, 608.2h): "whenever
//! another creature you control enters, you gain life equal to that
//! creature's toughness" reads the one member of the event group
//! (`Expr::Sum(Toughness, ObjSet::EventGroup)`), so a departed member is read
//! from its held image. Any `information` but `CurrentOrLastKnown`, and any
//! property but power, toughness or mana value, keeps today's refusal.
//!
//! The samples are written by hand in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::json::{self, Value};
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::arith::Expr;
use gx_ir::effect::Effect;
use gx_ir::filter::{ObjSet, PlayerRef, PlayerSet, Prop};
use gx_ir::value::Value as Num;

fn json(s: &str) -> Value {
    json::parse(s.as_bytes()).expect("sample JSON parses")
}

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

/// The event subject as the parser writes it.
const SUBJECT: &str = r#"{"kind":"EventSubject"}"#;

/// The property read as the parser writes it.
fn obj_prop(info: &str, prop: &str) -> String {
    format!(
        r#"{{"kind":"ObjectProperty","args":{{"information":"{info}","property":"{prop}","object":{SUBJECT}}}}}"#
    )
}

/// A single-event enters trigger over another creature you control whose
/// effect gains `amount` (its JSON) life.
fn enters_card(amount: &str) -> FaceRec {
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
                                    "kind": "GainLife",
                                    "args": {{
                                        "players": {{"kind": "One",
                                                     "args": {{"kind": "AbilityController"}}}},
                                        "amount": {amount}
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

/// The life amount the trigger's effect gains.
fn gained(f: &FaceRec) -> Result<Num, String> {
    let card = lower::lower(f)?;
    for a in &card.abilities {
        if let Ability::Triggered { body, .. } = a
            && let [Effect::GainLife(PlayerSet::One(PlayerRef::You), n)] = body.effects.as_slice()
        {
            return Ok(n.clone());
        }
    }
    panic!("no GainLife trigger: {card:?}");
}

/// CR 603.2, 608.2h, 208.1: the entering creature's toughness, read as the
/// total over the one-member event group the trigger fired for.
#[test]
fn the_event_subjects_toughness_lowers_to_the_group_sum() {
    assert_eq!(
        gained(&enters_card(&obj_prop("CurrentOrLastKnown", "Toughness"))),
        Ok(Num::Expr(Box::new(Expr::Sum(
            Prop::Toughness,
            ObjSet::EventGroup
        ))))
    );
}

/// CR 202.3: a mana value read the same way.
#[test]
fn the_event_subjects_mana_value_lowers_to_the_group_sum() {
    assert_eq!(
        gained(&enters_card(&obj_prop("CurrentOrLastKnown", "ManaValue"))),
        Ok(Num::Expr(Box::new(Expr::Sum(
            Prop::ManaValue,
            ObjSet::EventGroup
        ))))
    );
}

/// Any other information criterion over the event subject keeps today's
/// refusal: the group read is a last-known read only.
#[test]
fn another_information_over_the_event_subject_is_still_refused() {
    assert_eq!(
        gained(&enters_card(&obj_prop("Current", "Toughness")))
            .err()
            .as_deref(),
        Some("Expr::ObjectProperty")
    );
}

/// A property the engine does not read off the event subject refuses too.
#[test]
fn another_property_over_the_event_subject_is_still_refused() {
    assert_eq!(
        gained(&enters_card(&obj_prop("CurrentOrLastKnown", "Loyalty")))
            .err()
            .as_deref(),
        Some("Expr::ObjectProperty")
    );
}
