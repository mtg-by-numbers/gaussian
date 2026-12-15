//! `AttackDefenders::Any` lowering for "can't attack" prohibitions
//! (CR 508.1c, 613.11): ensures `judge()` admits `AttackDefenders::Any` so
//! static and continuous `Prohibit(Attack(Any))` cards lower and compile.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::statics::Op;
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
fn static_cant_attack_lowers_and_compiles() {
    let f = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Enchantment"],
                "supertypes": [],
                "subtypes": ["Aura"],
                "mana_cost": [{"Generic": 1}, {"Color": "White"}]
            },
            "abilities": [
                {"kind": "Enchant", "args": {"hosts": {"Permanents": {"kind": "CardType", "args": "Creature"}}}},
                {
                    "kind": "Static",
                    "args": {
                        "kind": "Ordinary",
                        "affected": {"Objects": {"kind": "One", "args": {"kind": "AttachedTo", "args": {"kind": "Source"}}}},
                        "changes": [
                            {"kind": "Rule", "args": {"Prohibit": {"Attack": "Any"}}},
                            {"kind": "Rule", "args": {"Prohibit": {"Block": {"kind": "Any"}}}}
                        ]
                    }
                }
            ]
        }"#,
    );
    assert!(
        gx_front::lower::families::lowered("AttackDefenders::Any"),
        "AttackDefenders::Any must be registered in rule::KINDS"
    );
    let card = lower::lower(&f).expect("cant-attack aura lowers");
    let row = layout::compile(&card, &Subtypes::default()).expect("cant-attack aura compiles");
    assert_eq!(row.statics.len(), 1);
    assert_eq!(row.statics[0].parts.len(), 2);
    assert!(matches!(row.statics[0].parts[0].op, Op::Rule(_)));
    assert!(matches!(row.statics[0].parts[1].op, Op::Rule(_)));
}

#[test]
fn continuous_cant_attack_until_end_of_turn_lowers_and_compiles() {
    let f = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Instant"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{"Color": "White"}]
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
                                    "kind": "CreateContinuousEffect",
                                    "args": {
                                        "source": {"kind": "Source"},
                                        "duration": "EndOfTurn",
                                        "evaluation": "Snapshot",
                                        "affected": {"Objects": {"kind": "Targets", "args": 0}},
                                        "changes": [
                                            {"kind": "Rule", "args": {"Prohibit": {"Attack": "Any"}}}
                                        ]
                                    }
                                }
                            }
                        }]
                    }
                }
            }]
        }"#,
    );
    let card = lower::lower(&f).expect("cant-attack instant lowers");
    let row = layout::compile(&card, &Subtypes::default()).expect("cant-attack instant compiles");
    assert_eq!(row.effects.spell.len(), 1);
    assert!(matches!(row.effects.spell[0][0].op, Op::Rule(_)));
}
