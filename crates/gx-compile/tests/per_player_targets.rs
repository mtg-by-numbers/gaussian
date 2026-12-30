//! Per-opponent "up to one target ..." (`Count::PerPlayer`) with "exile until
//! this leaves the battlefield" (`ReturnAfter`, CR 115.1c, 610.3): lowers to
//! seven independent optional targets (one per opponent seat offset) and
//! compiles a guarded loop over the union of targets.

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
        printed_pt: "Absent".into(),
        meld: None,
        card: v,
    }
}

#[test]
fn per_opponent_until_exile_lowers_and_compiles() {
    let card_json = r#"{
        "characteristics": {
            "card_types": ["Enchantment"],
            "mana_cost": [{"Generic": 1}, {"Color": "White"}, {"Color": "White"}],
            "subtypes": [],
            "supertypes": []
        },
        "abilities": [{
            "kind": "Triggered",
            "args": {
                "announcement": {
                    "modes": null,
                    "targets": [{
                        "chooser": null,
                        "constraints": [],
                        "count": {
                            "PerPlayer": {
                                "each": {"UpTo": {"args": 1, "kind": "Constant"}},
                                "players": {"args": {"kind": "AbilityController"}, "kind": "OpponentsOf"}
                            }
                        },
                        "distribute": null,
                        "filter": {"args": {"args": "Land", "kind": "CardType"}, "kind": "Not"},
                        "kind": {"Object": {"kind": "Permanent", "zones": ["Battlefield"]}},
                        "players": null,
                        "slot": 0
                    }]
                },
                "body": {
                    "instructions": [
                        {
                            "kind": "Effect",
                            "args": {
                                "result": 0,
                                "operation": {
                                    "kind": "Move",
                                    "args": {
                                        "destination": {"Exile": {"arrival": {"counters": [], "states": []}, "visibility": "FaceUp"}},
                                        "objects": {"args": 0, "kind": "Targets"},
                                        "qualifiers": []
                                    }
                                }
                            }
                        },
                        {
                            "kind": "Effect",
                            "args": {
                                "result": 4294967295,
                                "operation": {
                                    "kind": "ReturnAfter",
                                    "args": {
                                        "duration": {"WhileOnBattlefield": {"kind": "Source"}},
                                        "objects": {"args": {"phase": "After", "result": 0}, "kind": "Transition"}
                                    }
                                }
                            }
                        }
                    ]
                },
                "event": {
                    "ZoneChange": {
                        "from": null,
                        "objects": {"args": {"kind": "Source"}, "kind": "SameObject"},
                        "to": "Battlefield"
                    }
                },
                "intervening_if": null,
                "limits": {"per_turn": null, "total": null}
            }
        }]
    }"#;
    let rec = face_rec(card_json);
    let ir = lower::lower(&rec).expect("lowers");
    let st = Subtypes::default();
    let row = layout::compile(&ir, &st).expect("compiles");
    assert_eq!(row.triggers.len(), 1);
    let tr = &row.triggers[0];
    assert_eq!(tr.targets.len(), 7);
    assert_eq!(tr.up_to, 0x007f);

    // Verify each compiled target filter matches only its opponent seat
    // in both 4-seat and 2-seat games (and slots >= seats match nothing).
    let cand_for = |seat: u8| gx_prog::filter::Candidate {
        sig: (1u128 << (gx_prog::filter::sig::CTL + u32::from(seat)))
            | (1u128 << (gx_prog::filter::sig::TYPES + 3)), // Creature (nonland)
        ..Default::default()
    };
    let cx4 = gx_prog::filter::FilterCx {
        controller: 2,
        seats: 4,
        ..gx_prog::filter::FilterCx::EMPTY
    };
    // Seat 2's opponents in turn order: seats 3, 0, 1; slots 3..7 match nothing.
    for (i, want) in [
        (0, Some(3)),
        (1, Some(0)),
        (2, Some(1)),
        (3, None),
        (6, None),
    ] {
        for s in 0..4u8 {
            assert_eq!(
                gx_prog::filter::test(&tr.targets[i].filter, &cand_for(s), &cx4),
                want == Some(s),
                "4-seat slot {i} candidate seat {s}"
            );
        }
    }
    let cx2 = gx_prog::filter::FilterCx {
        controller: 0,
        seats: 2,
        ..gx_prog::filter::FilterCx::EMPTY
    };
    assert!(gx_prog::filter::test(
        &tr.targets[0].filter,
        &cand_for(1),
        &cx2
    ));
    assert!(!gx_prog::filter::test(
        &tr.targets[0].filter,
        &cand_for(0),
        &cx2
    ));
    assert!(!gx_prog::filter::test(
        &tr.targets[1].filter,
        &cand_for(1),
        &cx2
    ));
}

#[test]
fn a_required_target_for_each_opponent_has_seven_places_none_optional() {
    let card_json = r#"{
        "characteristics": {
            "card_types": ["Sorcery"],
            "mana_cost": [{"Color": "White"}],
            "subtypes": [],
            "supertypes": []
        },
        "abilities": [{
            "kind": "Spell",
            "args": {
                "announcement": {
                    "modes": null,
                    "targets": [{
                        "chooser": null,
                        "constraints": [],
                        "count": {
                            "PerPlayer": {
                                "each": {"Exactly": {"args": 1, "kind": "Constant"}},
                                "players": {"args": {"kind": "AbilityController"}, "kind": "OpponentsOf"}
                            }
                        },
                        "distribute": null,
                        "filter": {"args": "Creature", "kind": "CardType"},
                        "kind": {"Object": {"kind": "Permanent", "zones": ["Battlefield"]}},
                        "players": null,
                        "slot": 0
                    }]
                },
                "body": {
                    "instructions": [{
                        "kind": "Effect",
                        "args": {
                            "result": 0,
                            "operation": {
                                "kind": "Destroy",
                                "args": {"objects": {"args": 0, "kind": "Targets"}, "regenerate": true}
                            }
                        }
                    }]
                }
            }
        }]
    }"#;
    let rec = face_rec(card_json);
    let ir = lower::lower(&rec).expect("lowers");
    let row = layout::compile(&ir, &Subtypes::default()).expect("compiles");
    // CR 601.2c: every opponent's place must be filled; the engine passes over a player who is not there.
    assert_eq!((row.targets.len(), row.up_to), (7, 0));
}
