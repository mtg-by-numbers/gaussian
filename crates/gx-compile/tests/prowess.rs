//! Prowess keyword expansion (CR 702.108a, 702.108b): lowers `Keyword::Prowess`
//! on creatures and tokens into "Whenever you cast a noncreature spell, this
//! creature gets +1/+1 until end of turn."

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::statics::Op;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_prog::spell::{On, seat};

fn face_rec(card_json: &str) -> FaceRec {
    let v = json::parse(card_json.as_bytes()).expect("valid json");
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Test".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: v,
    }
}

#[test]
fn prowess_lowers_and_compiles_to_noncreature_cast_pump_trigger() {
    let f = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Creature"],
                "supertypes": [],
                "subtypes": ["Monk"],
                "mana_cost": [{"Color": "Red"}],
                "power_toughness": [1, 2]
            },
            "abilities": [
                {"kind": "Keyword", "args": {"kind": "Prowess"}}
            ]
        }"#,
    );
    let card = lower::lower(&f).expect("prowess creature lowers");
    let row = layout::compile(&card, &Subtypes::default()).expect("prowess creature compiles");
    assert_eq!(row.triggers.len(), 1);
    assert_eq!(row.triggers[0].on, On::Cast);
    assert_eq!(row.triggers[0].seat, seat::YOU);
    assert_eq!(row.effects.triggers.len(), 1);
    assert_eq!(row.effects.triggers[0].len(), 1);
    assert_eq!(row.effects.triggers[0][0].len(), 1);
    assert_eq!(row.effects.triggers[0][0][0].op, Op::ModPt { p: 1, t: 1 });
}

#[test]
fn multiple_prowess_instances_trigger_separately() {
    let f = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Creature"],
                "supertypes": [],
                "subtypes": ["Monk"],
                "mana_cost": [{"Color": "Blue"}],
                "power_toughness": [1, 1]
            },
            "abilities": [
                {"kind": "Keyword", "args": {"kind": "Prowess"}},
                {"kind": "Keyword", "args": {"kind": "Prowess"}}
            ]
        }"#,
    );
    let card = lower::lower(&f).expect("double prowess lowers");
    let row = layout::compile(&card, &Subtypes::default()).expect("double prowess compiles");
    assert_eq!(row.triggers.len(), 2, "CR 702.108b: separate triggers");
}

#[test]
fn token_with_prowess_lowers_and_compiles() {
    let f = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Sorcery"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{"Generic": 1}, {"Color": "Red"}]
            },
            "abilities": [{
                "kind": "Spell",
                "args": {
                    "announcement": {"modes": null, "targets": []},
                    "body": {
                        "instructions": [{
                            "kind": "Effect",
                            "args": {
                                "operation": {
                                    "kind": "CreateTokens",
                                    "args": {
                                        "entry": {"controller": null, "counters": [], "states": [], "tapped": false},
                                        "players": {"kind": "One", "args": {"kind": "AbilityController"}},
                                        "tokens": [{
                                            "amount": {"kind": "Constant", "args": 1},
                                            "recipe": {
                                                "Defined": {
                                                    "abilities": [{"kind": "Keyword", "args": {"kind": "Prowess"}}],
                                                    "abilities_of": null,
                                                    "card_types": ["Creature"],
                                                    "chosen_color": false,
                                                    "chosen_creature_type": false,
                                                    "colors": ["White"],
                                                    "name": "FromSubtypes",
                                                    "power_toughness": [{"kind": "Constant", "args": 1}, {"kind": "Constant", "args": 1}],
                                                    "subtypes": ["Monk"],
                                                    "supertypes": []
                                                }
                                            }
                                        }]
                                    }
                                }
                            }
                        }]
                    }
                }
            }]
        }"#,
    );
    let card = lower::lower(&f).expect("prowess token spell lowers");
    let row = layout::compile(&card, &Subtypes::default()).expect("prowess token spell compiles");
    assert_eq!(row.tokens.spell.len(), 1);
    assert_eq!(row.tokens.spell[0].row.triggers.len(), 1);
    assert_eq!(row.tokens.spell[0].row.triggers[0].on, On::Cast);
}

#[test]
fn has_keyword_prowess_still_refuses() {
    let f = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Instant"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{"Color": "Red"}]
            },
            "abilities": [{
                "kind": "Spell",
                "args": {
                    "announcement": {
                        "modes": null,
                        "targets": [{
                            "slot": 0,
                            "count": {"Exactly": {"kind": "Constant", "args": 1}},
                            "kind": {"Object": {"kind": "Permanent", "zones": ["Battlefield"]}},
                            "filter": {"kind": "HasKeyword", "args": {"kind": "Prowess"}},
                            "chooser": null,
                            "constraints": [],
                            "distribute": null,
                            "players": null
                        }]
                    },
                    "body": {
                        "instructions": [{
                            "kind": "Effect",
                            "args": {
                                "operation": {
                                    "kind": "Destroy",
                                    "args": {
                                        "recipients": {"kind": "Targets", "args": 0}
                                    }
                                }
                            }
                        }]
                    }
                }
            }]
        }"#,
    );
    let err = lower::lower(&f).unwrap_err();
    assert_eq!(err, "Keyword::Prowess");
}
