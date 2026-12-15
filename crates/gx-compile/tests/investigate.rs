//! Lowering and compilation for `Operation::Keyword` / `KeywordAction::Investigate`
//! (CR 701.16a): creating Clue artifact tokens with "{2}, Sacrifice this token: Draw a card."

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_prog::op::{Arg, Instr, Opcode};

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
    let ins: Vec<Instr> = row
        .ops
        .iter()
        .filter_map(|&op| Instr::decode(op).ok())
        .collect();
    let ops: Vec<Opcode> = ins.iter().map(|i| i.op).collect();
    let count = |op: Opcode| ops.iter().filter(|&&x| x == op).count();
    assert_eq!(
        count(Opcode::ForEachSeat),
        2,
        "one seat loop per investigate step"
    );
    assert_eq!(count(Opcode::CreateToken), 2);
    assert_eq!(count(Opcode::BatchOpen), 2);
    assert_eq!(count(Opcode::BatchClose), 2);
    // The batch wraps the loop, not the other way around: every BATCH_OPEN is
    // followed by its FOR_EACH_SEAT and its BATCH_CLOSE follows that loop's
    // NEXT (CR 101.4).
    for (i, op) in ops.iter().enumerate() {
        if *op != Opcode::BatchOpen {
            continue;
        }
        let head = i + 1;
        assert_eq!(
            ops[head],
            Opcode::ForEachSeat,
            "BATCH_OPEN must wrap the loop"
        );
        let Some(Arg::Imm(end)) = ins[head].args.get(2).copied() else {
            panic!("FOR_EACH_SEAT end is not an immediate");
        };
        let end = usize::from(end);
        assert_eq!(ops[end - 1], Opcode::Next, "the loop ends at NEXT");
        assert_eq!(ops[end], Opcode::BatchClose, "BATCH_CLOSE follows the loop");
    }
    let placeholders: Vec<Arg> = ins
        .iter()
        .filter(|i| i.op == Opcode::CreateToken)
        .map(|i| i.args[1])
        .collect();
    assert_eq!(placeholders, vec![Arg::Imm(0), Arg::Imm(1)]);
    assert_eq!(row.tokens.spell.len(), 2);
    assert!(row.tokens.spell.iter().all(|t| t.name == "Clue Token"));
}

#[test]
fn investigate_zero_times_emits_no_tokens() {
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
                                    "action": {"Investigate": {"times": {"kind": "Constant", "args": 0}}},
                                    "actor": {"kind": "One", "args": {"kind": "AbilityController"}}
                                }
                            }
                        }
                    }]}
                }
            }]
        }"#,
    );
    let card = lower::lower(&f).expect("investigate 0 lowers");
    let row = layout::compile(&card, &Subtypes::default()).expect("investigate 0 compiles");
    let ops: Vec<Opcode> = row
        .ops
        .iter()
        .filter_map(|&op| Instr::decode(op).ok().map(|i| i.op))
        .collect();
    assert!(!ops.contains(&Opcode::CreateToken));
    assert!(!ops.contains(&Opcode::BatchOpen));
    assert!(row.tokens.spell.is_empty());
}

#[test]
fn investigate_dynamic_or_out_of_range_count_refuses() {
    for times_json in [
        r#"{"kind": "AnnouncedX"}"#,
        r#"{"kind": "Constant", "args": -1}"#,
        r#"{"kind": "Constant", "args": 9}"#,
    ] {
        let raw = format!(
            r#"{{
                "characteristics": {{
                    "card_types": ["Sorcery"],
                    "supertypes": [],
                    "subtypes": [],
                    "mana_cost": [{{"Color": "Blue"}}],
                    "power_toughness": null
                }},
                "abilities": [{{
                    "kind": "Spell",
                    "args": {{
                        "announcement": {{"modes": null, "targets": []}},
                        "body": {{"instructions": [{{
                            "kind": "Effect",
                            "args": {{
                                "result": 4294967295,
                                "operation": {{
                                    "kind": "Keyword",
                                    "args": {{
                                        "action": {{"Investigate": {{"times": {times_json}}}}},
                                        "actor": {{"kind": "One", "args": {{"kind": "AbilityController"}}}}
                                    }}
                                }}
                            }}
                        }}]}}
                    }}
                }}]
            }}"#
        );
        assert_eq!(
            lower::lower(&face_rec(&raw)).unwrap_err(),
            "engine:investigate count",
            "expected refusal for times = {times_json}"
        );
    }
}

#[test]
fn investigate_nested_in_optional_lowers_unbatched() {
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
                        "kind": "Optional",
                        "args": {
                            "decider": {"kind": "AbilityController"},
                            "body": {"instructions": [{
                                "kind": "Effect",
                                "args": {
                                    "result": 4294967295,
                                    "operation": {
                                        "kind": "Keyword",
                                        "args": {
                                            "action": {"Investigate": {"times": {"kind": "Constant", "args": 2}}},
                                            "actor": {"kind": "One", "args": {"kind": "AbilityController"}}
                                        }
                                    }
                                }
                            }]}
                        }
                    }]}
                }
            }]
        }"#,
    );
    let card = lower::lower(&f).expect("nested optional investigate lowers");
    let row = layout::compile(&card, &Subtypes::default()).expect("nested optional compiles");
    let ops: Vec<Opcode> = row
        .ops
        .iter()
        .filter_map(|&op| Instr::decode(op).ok().map(|i| i.op))
        .collect();
    assert!(!ops.contains(&Opcode::BatchOpen));
    assert!(!ops.contains(&Opcode::BatchClose));
    assert_eq!(
        ops.iter().filter(|&&op| op == Opcode::CreateToken).count(),
        2
    );
    assert_eq!(row.tokens.spell.len(), 2);
}

#[test]
fn proliferate_lowers_and_compiles() {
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
    let card = lower::lower(&f).expect("proliferate lowers (CR 701.34a)");
    let row = layout::compile(&card, &Subtypes::default()).expect("proliferate compiles");
    let ops: Vec<Opcode> = row
        .ops
        .iter()
        .filter_map(|&op| Instr::decode(op).ok().map(|i| i.op))
        .collect();
    // CR 701.34a: one choice of any number of permanents and players.
    assert_eq!(
        ops.iter().filter(|&&op| op == Opcode::ChooseObjs).count(),
        1,
        "one choice over the whole set: {ops:?}"
    );
    assert!(!ops.contains(&Opcode::ChooseMay), "ops {ops:?}");
    assert!(ops.contains(&Opcode::AddCounters), "ops {ops:?}");
}

/// Compiles `card_json` and returns its op codes.
fn compiled_ops(card_json: &str) -> Vec<Opcode> {
    let card = lower::lower(&face_rec(card_json)).expect("investigate lowers");
    let row = layout::compile(&card, &Subtypes::default()).expect("investigate compiles");
    row.ops
        .iter()
        .filter_map(|&op| Instr::decode(op).ok().map(|i| i.op))
        .collect()
}

/// CR 701.16a: "each player investigates eight times" is eight Clue creations
/// in the seat loop; the loop's seat register and the creations' one shared
/// destination register fit the routine's registers.
#[test]
fn investigate_eight_times_each_player_compiles() {
    let ops = compiled_ops(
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
                                    "action": {"Investigate": {"times": {"kind": "Constant", "args": 8}}},
                                    "actor": {"kind": "All"}
                                }
                            }
                        }
                    }]}
                }
            }]
        }"#,
    );
    assert_eq!(
        ops.iter().filter(|&&op| op == Opcode::CreateToken).count(),
        8
    );
    assert!(ops.contains(&Opcode::ForEachSeat));
}

/// CR 701.16a: a target (`r0`) plus "you investigate eight times" compiles:
/// the eight creations share one destination register.
#[test]
fn investigate_eight_times_with_a_target_compiles() {
    let ops = compiled_ops(
        r#"{
            "characteristics": {
                "card_types": ["Instant"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{"Color": "White"}],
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
                                    "action": {"Investigate": {"times": {"kind": "Constant", "args": 8}}},
                                    "actor": {"kind": "One", "args": {"kind": "AbilityController"}}
                                }
                            }
                        }}
                    ]}
                }
            }]
        }"#,
    );
    assert_eq!(
        ops.iter().filter(|&&op| op == Opcode::CreateToken).count(),
        8
    );
    assert!(ops.contains(&Opcode::Destroy));
}
