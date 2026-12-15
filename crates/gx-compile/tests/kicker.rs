//! Lowering and compilation for `Mechanic::Kicker` and `ObjectState::Kicked`
//! (CR 702.33a, 702.33b, 702.33d, 702.33e): mana-only kicker lowers to
//! `Casting::Kicker(Pips)` and compiles to a `flag::KICK` casting record;
//! `ObjectMatches(Source, State("Kicked"))` lowers to `Cond::Kicked` and
//! compiles to `GET rD, ctx.self, #7` + `NE rD, rD, #0`.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::routine::assemble_text;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_prog::casting::flag;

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
fn kicker_spell_with_kicked_branch_lowers_and_compiles() {
    let f = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Sorcery"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{"Generic": 1}, {"Color": "Blue"}],
                "power_toughness": null
            },
            "abilities": [
                {
                    "kind": "Mechanic",
                    "args": {
                        "mechanic": "Kicker",
                        "cost": {"parts": [{"Mana": [{"Generic": 2}, {"Color": "Red"}]}]},
                        "amount": null,
                        "filter": null
                    }
                },
                {
                    "kind": "Spell",
                    "args": {
                        "announcement": {"modes": null, "targets": []},
                        "body": {"instructions": [
                            {
                                "kind": "Effect",
                                "args": {
                                    "result": 0,
                                    "operation": {
                                        "kind": "Draw",
                                        "args": {
                                            "amount": {"kind": "Constant", "args": 1},
                                            "players": {"kind": "One", "args": {"kind": "AbilityController"}}
                                        }
                                    }
                                }
                            },
                            {
                                "kind": "If",
                                "args": {
                                    "condition": {
                                        "kind": "ObjectMatches",
                                        "args": {
                                            "object": {"kind": "Source"},
                                            "filter": {"kind": "State", "args": "Kicked"}
                                        }
                                    },
                                    "then": {"instructions": [{
                                        "kind": "Effect",
                                        "args": {
                                            "result": 1,
                                            "operation": {
                                                "kind": "Draw",
                                                "args": {
                                                    "amount": {"kind": "Constant", "args": 2},
                                                    "players": {"kind": "One", "args": {"kind": "AbilityController"}}
                                                }
                                            }
                                        }
                                    }]},
                                    "otherwise": {"instructions": []}
                                }
                            }
                        ]}
                    }
                }
            ]
        }"#,
    );
    let card = lower::lower(&f).expect("kicker spell lowers");
    let row = layout::compile(&card, &Subtypes::default()).expect("kicker spell compiles");
    assert_eq!(row.casting.records.len(), 1);
    assert_eq!(row.casting.records[0].flags, flag::KICK);
    assert_eq!(row.casting.records[0].pips, [0, 0, 0, 1, 0, 0, 0, 2]);
    // CR 903.4: colour identity includes both printed Blue (bit 1) and kicker Red (bit 3).
    assert_eq!(row.identity, (1 << 1) | (1 << 3));
    let want = assemble_text(
        "DRAW ctx.controller, #1\n\
         GET r0, ctx.self, #7\n\
         NE r0, r0, #0\n\
         JUMP_IF r0, #5\n\
         JUMP #6\n\
         DRAW ctx.controller, #2\n\
         RET",
    )
    .expect("expected ops");
    assert_eq!(format!("{:?}", row.ops), format!("{want:?}"));
}

#[test]
fn two_kickers_compile_in_order_and_three_refuse() {
    let mk = |k: &str| {
        format!(
            r#"{{
                "kind": "Mechanic",
                "args": {{
                    "mechanic": "Kicker",
                    "cost": {{"parts": [{{"Mana": [{{"Color": "{k}"}}]}}]}},
                    "amount": null,
                    "filter": null
                }}
            }}"#
        )
    };
    let make = |ks: &[&str]| {
        let ab = ks.iter().map(|k| mk(k)).collect::<Vec<_>>().join(",");
        face_rec(&format!(
            r#"{{
                "characteristics": {{
                    "card_types": ["Creature"],
                    "supertypes": [],
                    "subtypes": ["Angel"],
                    "mana_cost": [{{"Generic": 2}}, {{"Color": "White"}}],
                    "power_toughness": [3, 3]
                }},
                "abilities": [{ab}]
            }}"#
        ))
    };
    let two = lower::lower(&make(&["Black", "Red"])).expect("two kickers lower");
    let row = layout::compile(&two, &Subtypes::default()).expect("two kickers compile");
    assert_eq!(row.casting.records.len(), 2);
    assert_eq!(row.casting.records[0].flags, flag::KICK);
    assert_eq!(row.casting.records[0].pips, [0, 0, 1, 0, 0, 0, 0, 0]);
    assert_eq!(row.casting.records[1].flags, flag::KICK);
    assert_eq!(row.casting.records[1].pips, [0, 0, 0, 1, 0, 0, 0, 0]);
    assert_eq!(row.identity, (1 << 0) | (1 << 2) | (1 << 3));

    let three = lower::lower(&make(&["Black", "Red", "Green"])).expect("three kickers lower");
    assert_eq!(
        layout::compile(&three, &Subtypes::default()).unwrap_err(),
        "engine:kicker count"
    );
}

#[test]
fn etb_intervening_kicked_lowers_and_compiles_with_kicked_cond() {
    let f = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Creature"],
                "supertypes": [],
                "subtypes": ["Goblin"],
                "mana_cost": [{"Color": "Red"}],
                "power_toughness": [1, 1]
            },
            "abilities": [
                {
                    "kind": "Mechanic",
                    "args": {
                        "mechanic": "Kicker",
                        "cost": {"parts": [{"Mana": [{"Generic": 1}, {"Color": "Red"}]}]},
                        "amount": null,
                        "filter": null
                    }
                },
                {
                    "kind": "Triggered",
                    "args": {
                        "announcement": {"modes": null, "targets": []},
                        "event": {"ZoneChange": {
                            "from": null,
                            "to": "Battlefield",
                            "objects": {"kind": "SameObject", "args": {"kind": "Source"}}
                        }},
                        "intervening_if": {
                            "kind": "ObjectMatches",
                            "args": {
                                "object": {"kind": "Source"},
                                "filter": {"kind": "State", "args": "Kicked"}
                            }
                        },
                        "limits": {"per_turn": null, "total": null},
                        "body": {"instructions": [{
                            "kind": "Effect",
                            "args": {
                                "result": 0,
                                "operation": {
                                    "kind": "Draw",
                                    "args": {
                                        "amount": {"kind": "Constant", "args": 1},
                                        "players": {"kind": "One", "args": {"kind": "AbilityController"}}
                                    }
                                }
                            }
                        }]}
                    }
                }
            ]
        }"#,
    );
    let card = lower::lower(&f).expect("kicker ETB lowers");
    let row = layout::compile(&card, &Subtypes::default()).expect("kicker ETB compiles");
    assert_eq!(row.triggers.len(), 1);
    assert_eq!(row.triggers[0].cond.kind, gx_prog::spell::cond::KICKED);
}

#[test]
fn non_mana_and_flex_kicker_costs_refuse() {
    let non_mana = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Creature"],
                "supertypes": [],
                "subtypes": ["Elf"],
                "mana_cost": [{"Color": "Green"}],
                "power_toughness": [1, 1]
            },
            "abilities": [{
                "kind": "Mechanic",
                "args": {
                    "mechanic": "Kicker",
                    "cost": {"parts": [{"Life": {"kind": "Constant", "args": 3}}]},
                    "amount": null,
                    "filter": null
                }
            }]
        }"#,
    );
    assert_eq!(
        lower::lower(&non_mana).unwrap_err(),
        "engine:mechanic Kicker"
    );

    let x_kicker = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Sorcery"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{"Color": "Red"}],
                "power_toughness": null
            },
            "abilities": [{
                "kind": "Mechanic",
                "args": {
                    "mechanic": "Kicker",
                    "cost": {"parts": [{"Mana": ["X"]}]},
                    "amount": null,
                    "filter": null
                }
            }]
        }"#,
    );
    assert_eq!(
        lower::lower(&x_kicker).unwrap_err(),
        "engine:mechanic Kicker"
    );
}
