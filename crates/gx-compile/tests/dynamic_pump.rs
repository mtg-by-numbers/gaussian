//! Lowering and compilation for computed `Pump` amounts in
//! `CreateContinuousEffect` (CR 611.2d, 613.4c): negative multiples of a count
//! (`-N/-N` per Swamp) and aggregates (`+X/+X` for greatest power).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::routine::assemble_text;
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
        meld: None,
        card: v,
    }
}

#[test]
fn negative_multiply_pump_lowers_and_compiles() {
    let f = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Sorcery"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{"Generic": 2}, {"Color": "Black"}, {"Color": "Black"}],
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
                                "kind": "CreateContinuousEffect",
                                "args": {
                                    "affected": {"Objects": {"kind": "Zone", "args": {
                                        "kind": "Permanent",
                                        "scope": {"Shared": "Battlefield"},
                                        "filter": {"kind": "CardType", "args": "Creature"}
                                    }}},
                                    "changes": [{
                                        "kind": "Pump",
                                        "args": {
                                            "power": {"kind": "Multiply", "args": [
                                                {"kind": "Constant", "args": -1},
                                                {"kind": "CountObjects", "args": {"kind": "Zone", "args": {
                                                    "kind": "Permanent",
                                                    "scope": {"Shared": "Battlefield"},
                                                    "filter": {"kind": "AllOf", "args": [
                                                        {"kind": "Subtype", "args": "Swamp"},
                                                        {"kind": "ControlledBy", "args": {"kind": "One", "args": {"kind": "AbilityController"}}}
                                                    ]}
                                                }}}
                                            ]},
                                            "toughness": {"kind": "Multiply", "args": [
                                                {"kind": "Constant", "args": -1},
                                                {"kind": "CountObjects", "args": {"kind": "Zone", "args": {
                                                    "kind": "Permanent",
                                                    "scope": {"Shared": "Battlefield"},
                                                    "filter": {"kind": "AllOf", "args": [
                                                        {"kind": "Subtype", "args": "Swamp"},
                                                        {"kind": "ControlledBy", "args": {"kind": "One", "args": {"kind": "AbilityController"}}}
                                                    ]}
                                                }}}
                                            ]}
                                        }
                                    }],
                                    "duration": "EndOfTurn",
                                    "evaluation": "Snapshot",
                                    "source": {"kind": "Source"}
                                }
                            }
                        }
                    }]}
                }
            }]
        }"#,
    );
    let card = lower::lower(&f).expect("negative multiply pump lowers");
    let row =
        layout::compile(&card, &Subtypes::default()).expect("negative multiply pump compiles");
    assert_eq!(row.effects.spell.len(), 1);
    assert!(row.effects.spell[0][0].from_regs);
    let want = assemble_text(
        "SET_OP s0, s0, #0\n\
         FOR_EACH_OBJ r0, #0, #4\n\
         SET_ADD s0, r0, #0\n\
         NEXT #1\n\
         COUNT r0, #10\n\
         SUB r1, #0, r0\n\
         LOAD r6, r1\n\
         LOAD r7, r1\n\
         ADD_EFFECT #256, ctx.self, #1\n\
         RET",
    )
    .expect("expected ops assemble");
    assert_eq!(format!("{:?}", row.ops), format!("{want:?}"));
}

#[test]
fn aggregate_max_power_pump_lowers_and_compiles() {
    let f = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Sorcery"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{"Generic": 2}, {"Color": "Green"}, {"Color": "Green"}],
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
                                "kind": "CreateContinuousEffect",
                                "args": {
                                    "affected": {"Objects": {"kind": "Zone", "args": {
                                        "kind": "Permanent",
                                        "scope": {"Shared": "Battlefield"},
                                        "filter": {"kind": "AllOf", "args": [
                                            {"kind": "CardType", "args": "Creature"},
                                            {"kind": "ControlledBy", "args": {"kind": "One", "args": {"kind": "AbilityController"}}}
                                        ]}
                                    }}},
                                    "changes": [
                                        {"kind": "GrantKeyword", "args": {"kind": "Trample"}},
                                        {
                                            "kind": "Pump",
                                            "args": {
                                                "power": {"kind": "Aggregate", "args": {
                                                    "aggregation": "Maximum",
                                                    "property": "Power",
                                                    "objects": {"kind": "Zone", "args": {
                                                        "kind": "Permanent",
                                                        "scope": {"Shared": "Battlefield"},
                                                        "filter": {"kind": "AllOf", "args": [
                                                            {"kind": "CardType", "args": "Creature"},
                                                            {"kind": "ControlledBy", "args": {"kind": "One", "args": {"kind": "AbilityController"}}}
                                                        ]}
                                                    }}
                                                }},
                                                "toughness": {"kind": "Aggregate", "args": {
                                                    "aggregation": "Maximum",
                                                    "property": "Power",
                                                    "objects": {"kind": "Zone", "args": {
                                                        "kind": "Permanent",
                                                        "scope": {"Shared": "Battlefield"},
                                                        "filter": {"kind": "AllOf", "args": [
                                                            {"kind": "CardType", "args": "Creature"},
                                                            {"kind": "ControlledBy", "args": {"kind": "One", "args": {"kind": "AbilityController"}}}
                                                        ]}
                                                    }}
                                                }}
                                            }
                                        }
                                    ],
                                    "duration": "EndOfTurn",
                                    "evaluation": "Snapshot",
                                    "source": {"kind": "Source"}
                                }
                            }
                        }
                    }]}
                }
            }]
        }"#,
    );
    let card = lower::lower(&f).expect("aggregate pump lowers");
    let row = layout::compile(&card, &Subtypes::default()).expect("aggregate pump compiles");
    assert_eq!(row.effects.spell.len(), 1);
    assert_eq!(row.effects.spell[0].len(), 2);
    assert!(row.effects.spell[0][1].from_regs);
}
