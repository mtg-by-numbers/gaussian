//! The lowered event-subject property read compiles: a single-event enters
//! trigger that gains life equal to the entering creature's toughness reads
//! its one-member event group, so the trigger carries the `GROUP` this-bit
//! and no batch word (CR 603.2, 608.2h). The routine text is printed for the
//! scenario's `def` line.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_front::json::{self, Value};
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_prog::filter::Filter as ProgFilter;
use gx_prog::op::disassemble;
use gx_prog::spell::{On, this};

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

/// A single-event enters trigger over another creature you control whose
/// effect gains life equal to that creature's toughness.
fn enters_card() -> FaceRec {
    face(
        r#"{
            "characteristics": {
                "card_types": ["Enchantment"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{"Generic": 2}]
            },
            "abilities": [{
                "kind": "Triggered",
                "args": {
                    "event": {
                        "ZoneChange": {
                            "from": null,
                            "to": "Battlefield",
                            "objects": {
                                "kind": "AllOf",
                                "args": [
                                    {"kind": "CardType", "args": "Creature"},
                                    {"kind": "ControlledBy",
                                      "args": {"kind": "One",
                                                "args": {"kind": "AbilityController"}}}
                                ]
                            }
                        }
                    },
                    "body": {
                        "instructions": [{
                            "kind": "Effect",
                            "args": {
                                "operation": {
                                    "kind": "GainLife",
                                    "args": {
                                        "players": {"kind": "One",
                                                     "args": {"kind": "AbilityController"}},
                                        "amount": {
                                            "kind": "ObjectProperty",
                                            "args": {
                                                "information": "CurrentOrLastKnown",
                                                "property": "Toughness",
                                                "object": {"kind": "EventSubject"}
                                            }
                                        }
                                    }
                                }
                            }
                        }]
                    }
                }
            }]
        }"#,
    )
}

/// CR 603.2, 608.2h: the trigger reads its event group of one member, so it
/// compiles without `engine:event group without a batch of objects`.
#[test]
fn an_enters_trigger_reading_the_subjects_toughness_compiles() {
    let card = lower::lower(&enters_card()).expect("the toughness read lowers");
    let row = layout::compile(&card, &Subtypes::default()).expect("the single-event group read");
    assert_eq!(row.triggers.len(), 1);
    let tr = &row.triggers[0];
    assert_eq!(tr.on, On::Enter);
    assert!(
        !tr.batch,
        "no batch word: one occurrence per entering object"
    );
    assert_ne!(tr.this & this::GROUP, 0, "the routine reads the group");
    assert_eq!(tr.this & this::BATCH, 0, "no batch of objects");
    let decoded = ProgFilter::decode(&tr.words).expect("event-group filter in words");
    assert!(decoded.is_event_group());
    let mut text = String::new();
    disassemble(&tr.ops, &mut text).expect("the routine disassembles");
    println!("{text}");
}
