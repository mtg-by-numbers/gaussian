//! `Recipients::Union` lowering (CR 120.2, 122.1, 608.2f): expands a union of
//! damage or counter recipients into one simultaneous batch (`BATCH_OPEN`..`BATCH_CLOSE`).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::effect::Effect;
use gx_prog::op::{Instr, Opcode};

fn opcodes(ops: &[gx_prog::op::d02_ir_program_filters::Op]) -> Vec<Opcode> {
    ops.iter()
        .map(|o| Instr::decode(*o).expect("valid op").op)
        .collect()
}

fn batch_arms(effects: &[Effect]) -> &[Effect] {
    assert_eq!(effects.len(), 1, "union lowers to one simultaneous batch");
    let Effect::If {
        then, otherwise, ..
    } = &effects[0]
    else {
        panic!("expected simultaneous batch wrapper, got {:?}", effects[0]);
    };
    assert!(otherwise.is_empty());
    then
}

fn assert_single_batch(ops: &[gx_prog::op::d02_ir_program_filters::Op]) {
    let mut codes = opcodes(ops);
    // `assemble_text` appends a sentinel `Op::ZERO` (`Ret`) past `RET`.
    while codes.last() == Some(&Opcode::Ret) {
        codes.pop();
    }
    assert_eq!(
        codes.iter().filter(|&&c| c == Opcode::BatchOpen).count(),
        1,
        "expected exactly one BATCH_OPEN, got {codes:?}"
    );
    assert_eq!(
        codes.iter().filter(|&&c| c == Opcode::BatchClose).count(),
        1,
        "expected exactly one BATCH_CLOSE, got {codes:?}"
    );
    assert_eq!(codes.first(), Some(&Opcode::BatchOpen), "{codes:?}");
    assert_eq!(codes.last(), Some(&Opcode::BatchClose), "{codes:?}");
}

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
fn deal_damage_union_of_creatures_and_players_lowers_and_compiles() {
    let f = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Sorcery"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": ["X", {"Color": "Red"}]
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
                                    "kind": "DealDamage",
                                    "args": {
                                        "source": {"kind": "Source"},
                                        "amount": {"kind": "AnnouncedX"},
                                        "preventable": true,
                                        "recipients": {
                                            "kind": "Union",
                                            "args": [
                                                {
                                                    "kind": "Objects",
                                                    "args": {
                                                        "kind": "Zone",
                                                        "args": {
                                                            "scope": {"Shared": "Battlefield"},
                                                            "kind": "Permanent",
                                                            "filter": {
                                                                "kind": "AllOf",
                                                                "args": [
                                                                    {"kind": "CardType", "args": "Creature"},
                                                                    {"kind": "Not", "args": {"kind": "HasKeyword", "args": {"kind": "Flying"}}}
                                                                ]
                                                            }
                                                        }
                                                    }
                                                },
                                                {
                                                    "kind": "Players",
                                                    "args": {"kind": "All"}
                                                }
                                            ]
                                        }
                                    }
                                }
                            }
                        }]
                    }
                }
            }]
        }"#,
    );
    let card = lower::lower(&f).expect("union damage lowers");
    let Ability::Spell(body) = &card.abilities[0] else {
        panic!("expected spell ability");
    };
    let arms = batch_arms(&body.effects);
    assert_eq!(arms.len(), 2);
    assert!(matches!(arms[0], Effect::Damage { .. }));
    assert!(matches!(arms[1], Effect::Damage { .. }));
    let row = layout::compile(&card, &Subtypes::default()).expect("union damage compiles");
    assert_single_batch(&row.ops);
    assert_eq!(
        opcodes(&row.ops)
            .iter()
            .filter(|&&c| c == Opcode::DealDamage)
            .count(),
        2
    );
}

#[test]
fn deal_damage_union_of_target_and_controller_lowers_and_compiles() {
    let f = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Instant"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{"Generic": 1}, {"Color": "Red"}]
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
                            "filter": {"kind": "CardType", "args": "Creature"},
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
                                    "kind": "DealDamage",
                                    "args": {
                                        "source": {"kind": "Source"},
                                        "amount": {"kind": "Constant", "args": 2},
                                        "preventable": true,
                                        "recipients": {
                                            "kind": "Union",
                                            "args": [
                                                {"kind": "Targets", "args": 0},
                                                {
                                                    "kind": "Players",
                                                    "args": {
                                                        "kind": "One",
                                                        "args": {
                                                            "kind": "ControllerOf",
                                                            "args": {"kind": "Target", "args": {"slot": 0, "index": 0}}
                                                        }
                                                    }
                                                }
                                            ]
                                        }
                                    }
                                }
                            }
                        }]
                    }
                }
            }]
        }"#,
    );
    let card = lower::lower(&f).expect("target + controller damage lowers");
    let row =
        layout::compile(&card, &Subtypes::default()).expect("target + controller damage compiles");
    assert_eq!(row.targets.len(), 1);
    assert_single_batch(&row.ops);
}

#[test]
fn put_counters_union_lowers_and_compiles() {
    let f = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Sorcery"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{"Color": "Green"}]
            },
            "abilities": [{
                "kind": "Spell",
                "args": {
                    "announcement": {
                        "modes": null,
                        "targets": [
                            {
                                "slot": 0,
                                "count": {"Exactly": {"kind": "Constant", "args": 1}},
                                "kind": {"Object": {"kind": "Permanent", "zones": ["Battlefield"]}},
                                "filter": {"kind": "CardType", "args": "Creature"},
                                "chooser": null,
                                "constraints": [],
                                "distribute": null,
                                "players": null
                            },
                            {
                                "slot": 1,
                                "count": {"Exactly": {"kind": "Constant", "args": 1}},
                                "kind": {"Object": {"kind": "Permanent", "zones": ["Battlefield"]}},
                                "filter": {"kind": "CardType", "args": "Creature"},
                                "chooser": null,
                                "constraints": [],
                                "distribute": null,
                                "players": null
                            }
                        ]
                    },
                    "body": {
                        "instructions": [{
                            "kind": "Effect",
                            "args": {
                                "operation": {
                                    "kind": "PutCounters",
                                    "args": {
                                        "placements": [{
                                            "selection": null,
                                            "kind": {"PowerToughness": [1, 1]},
                                            "amount": {"kind": "Constant", "args": 1},
                                            "recipients": {
                                                "kind": "Union",
                                                "args": [
                                                    {"kind": "Targets", "args": 0},
                                                    {"kind": "Targets", "args": 1}
                                                ]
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
    let card = lower::lower(&f).expect("union counters lowers");
    let Ability::Spell(body) = &card.abilities[0] else {
        panic!("expected spell ability");
    };
    let arms = batch_arms(&body.effects);
    assert_eq!(arms.len(), 2);
    assert!(matches!(arms[0], Effect::AddCounters { .. }));
    assert!(matches!(arms[1], Effect::AddCounters { .. }));
    let row = layout::compile(&card, &Subtypes::default()).expect("union counters compiles");
    assert_eq!(row.targets.len(), 2);
    assert_single_batch(&row.ops);
}

#[test]
fn empty_union_refuses() {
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
                    "announcement": {"modes": null, "targets": []},
                    "body": {
                        "instructions": [{
                            "kind": "Effect",
                            "args": {
                                "operation": {
                                    "kind": "DealDamage",
                                    "args": {
                                        "source": {"kind": "Source"},
                                        "amount": {"kind": "Constant", "args": 1},
                                        "preventable": true,
                                        "recipients": {"kind": "Union", "args": []}
                                    }
                                }
                            }
                        }]
                    }
                }
            }]
        }"#,
    );
    assert!(lower::lower(&f).is_err());
}
