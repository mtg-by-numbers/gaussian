//! Lowering and compilation for `Operation::Keyword` / `KeywordAction::Investigate`
//! (CR 701.16a): creating Clue artifact tokens with "{2}, Sacrifice this token: Draw a card."

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;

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
        card: v,
    }
}

#[test]
fn investigate_once_for_target_controller_lowers_and_compiles() {
    let f = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Instant"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{"Generic": 1}, {"Color": "White"}],
                "power_toughness": null
            },
            "abilities": [{
                "kind": "Spell",
                "args": {
                    "announcement": {
                        "modes": null,
                        "targets": [{
                            "chooser": null,
                            "constraints": [],
                            "count": {"Exactly": {"kind": "Constant", "args": 1}},
                            "distribute": null,
                            "filter": {"kind": "CardType", "args": "Creature"},
                            "kind": {"Object": {"kind": "Permanent", "zones": ["Battlefield"]}},
                            "players": null,
                            "slot": 0
                        }]
                    },
                    "body": {"instructions": [
                        {"kind": "Effect", "args": {
                            "result": 4294967295,
                            "operation": {
                                "kind": "Destroy",
                                "args": {
                                    "objects": {"kind": "One", "args": {"kind": "Target", "args": {"index": 0, "slot": 0}}},
                                    "regeneration": true
                                }
                            }
                        }},
                        {"kind": "Effect", "args": {
                            "result": 4294967294,
                            "operation": {
                                "kind": "Keyword",
                                "args": {
                                    "action": {"Investigate": {"times": null}},
                                    "actor": {"kind": "One", "args": {"kind": "ControllerOf", "args": {"kind": "Target", "args": {"index": 0, "slot": 0}}}}
                                }
                            }
                        }}
                    ]}
                }
            }]
        }"#,
    );
    let card = lower::lower(&f).expect("investigate lowers");
    let row = layout::compile(&card, &Subtypes::default()).expect("investigate compiles");
    assert_eq!(row.tokens.spell.len(), 1);
    let clue = &row.tokens.spell[0];
    assert_eq!(clue.name, "Clue Token");
    assert_eq!(clue.row.colours, 0);
    assert_eq!(clue.row.abilities.len(), 1);
    assert_eq!(clue.row.abilities[0].cost[gx_prog::spell::GENERIC], 2);
}

#[test]
fn investigate_multiple_times_and_each_player_lowers_and_compiles() {
    let f = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Sorcery"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{"Generic": 2}, {"Color": "Blue"}],
                "power_toughness": null
            },
            "abilities": [{
                "kind": "Spell",
                "args": {
                    "announcement": {"modes": null, "targets": []},
                    "body": {"instructions": [{
                        "kind": "Effect",
                        "args": {
                            "result": 4294967295,
                            "operation": {
                                "kind": "Keyword",
                                "args": {
                                    "action": {"Investigate": {"times": {"kind": "Constant", "args": 2}}},
                                    "actor": {"kind": "All"}
                                }
                            }
                        }
                    }]}
                }
            }]
        }"#,
    );
    let card = lower::lower(&f).expect("multi-player investigate lowers");
    let row =
        layout::compile(&card, &Subtypes::default()).expect("multi-player investigate compiles");
    assert_eq!(row.tokens.spell.len(), 1);
    assert_eq!(row.tokens.spell[0].name, "Clue Token");
}

#[test]
fn unlowered_keyword_action_refuses_by_action_kind() {
    let f = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Sorcery"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{"Color": "Blue"}],
                "power_toughness": null
            },
            "abilities": [{
                "kind": "Spell",
                "args": {
                    "announcement": {"modes": null, "targets": []},
                    "body": {"instructions": [{
                        "kind": "Effect",
                        "args": {
                            "result": 4294967295,
                            "operation": {
                                "kind": "Keyword",
                                "args": {
                                    "action": {"Proliferate": {"times": null}},
                                    "actor": {"kind": "One", "args": {"kind": "AbilityController"}}
                                }
                            }
                        }
                    }]}
                }
            }]
        }"#,
    );
    assert_eq!(lower::lower(&f).unwrap_err(), "KeywordAction::Proliferate");
}
