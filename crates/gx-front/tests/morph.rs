//! `Morph` and `Disguise` `Ability::Mechanic` lowering (CR 702.37a, 702.168a,
//! 708.4): a mana-only turn-face-up cost with no filter or amount lowers to
//! `Ability::Keyword(Keyword::Morph(cost))` or `Keyword::Disguise(cost)`;
//! non-mana costs, `{X}` costs, or a filter/amount refuse `engine:mechanic <name>`.
//! Invented stand-in faces only.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::ir::ability::Ability;
use gx_front::ir::cost::ManaCost;
use gx_front::ir::keyword::Keyword;
use gx_front::json::{self, Value};
use gx_front::lower;
use gx_front::ogram::FaceRec;

/// Minimal schema matching `schema-239.json` for `Ability::Mechanic` faces.
fn mini_schema() -> Value {
    json::parse(
        br#"{
            "schema": {
                "types": {
                    "Ability": {
                        "Enum": {
                            "adjacent": true,
                            "variants": [
                                ["WithPresentation", {"Named": [
                                    ["label", {"Option": {"Named": "String"}}],
                                    ["reminder", {"Named": "bool"}],
                                    ["ability", {"Named": "Ability"}]
                                ]}],
                                ["Mechanic", {"Named": [
                                    ["mechanic", {"Named": "Mechanic"}],
                                    ["cost", {"Option": {"Named": "Cost"}}],
                                    ["amount", {"Option": {"Named": "Expr"}}],
                                    ["filter", {"Option": {"Named": "ObjectFilter"}}]
                                ]}]
                            ]
                        }
                    },
                    "Cost": {
                        "Struct": {
                            "Named": [
                                ["parts", {"Vec": {"Named": "CostPart"}}]
                            ]
                        }
                    },
                    "CostPart": {
                        "Enum": {
                            "adjacent": false,
                            "variants": [
                                ["Mana", {"Tuple": [{"Vec": {"Named": "ManaSymbol"}}]}],
                                ["TapSymbol", "Unit"],
                                ["Life", {"Tuple": [{"Named": "Expr"}]}],
                                ["Reveal", {"Tuple": [{"Named": "ObjectFilter"}]}]
                            ]
                        }
                    },
                    "ManaSymbol": {
                        "Enum": {
                            "adjacent": false,
                            "variants": [
                                ["Generic", {"Tuple": [{"Named": "u32"}]}],
                                ["Color", {"Tuple": [{"Named": "ManaColor"}]}],
                                ["X", "Unit"]
                            ]
                        }
                    },
                    "Expr": {
                        "Enum": {
                            "adjacent": true,
                            "variants": [
                                ["Constant", {"Tuple": [{"Named": "i64"}]}]
                            ]
                        }
                    },
                    "ObjectFilter": {
                        "Enum": {
                            "adjacent": true,
                            "variants": [
                                ["Any", "Unit"]
                            ]
                        }
                    }
                }
            }
        }"#,
    )
    .expect("schema parses")
}

fn creature_face(abilities_json: &str) -> FaceRec {
    let card_json = format!(
        r#"{{
            "characteristics": {{
                "card_types": ["Creature"],
                "supertypes": [],
                "subtypes": ["Beast"],
                "color_indicator": [],
                "mana_cost": [{{"Generic": 3}}, {{"Color": "Green"}}],
                "power_toughness": [3, 3]
            }},
            "abilities": [{abilities_json}]
        }}"#
    );
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000001073".into(),
        name: "Stub Morph Creature".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json::parse(card_json.as_bytes()).expect("card json parses"),
    }
}

fn mech_node(mechanic: &str, cost_json: &str, amount_json: &str, filter_json: &str) -> String {
    format!(
        r#"{{
            "kind": "WithPresentation",
            "args": {{
                "ability": {{
                    "kind": "Mechanic",
                    "args": {{
                        "mechanic": "{mechanic}",
                        "cost": {cost_json},
                        "amount": {amount_json},
                        "filter": {filter_json}
                    }}
                }},
                "label": null,
                "reminder": true
            }}
        }}"#
    )
}

fn mana(pips: [u8; 6], generic: u8) -> ManaCost {
    ManaCost {
        pips,
        generic,
        ..ManaCost::default()
    }
}

/// CR 702.37a, 708.4: a `Morph` mechanic with cost `{2}{G}` lowers to
/// `Ability::Keyword(Keyword::Morph(cost))`.
#[test]
fn morph_mana_cost_lowers_to_keyword() {
    let raw = mini_schema();
    let schema = Schema::new(&raw).expect("schema");
    let f = creature_face(&mech_node(
        "Morph",
        r#"{"parts": [{"Mana": [{"Generic": 2}, {"Color": "Green"}]}]}"#,
        "null",
        "null",
    ));
    let lowered = lower::judge(&schema, &f).expect("morph face lowers");
    let want = mana([0, 0, 0, 0, 1, 0], 2);
    assert_eq!(
        lowered.card.abilities,
        vec![Ability::Keyword(Keyword::Morph(want))]
    );
}

/// CR 702.168a, 708.4: a `Disguise` mechanic with cost `{1}{R}` lowers to
/// `Ability::Keyword(Keyword::Disguise(cost))`.
#[test]
fn disguise_mana_cost_lowers_to_keyword() {
    let raw = mini_schema();
    let schema = Schema::new(&raw).expect("schema");
    let f = creature_face(&mech_node(
        "Disguise",
        r#"{"parts": [{"Mana": [{"Generic": 1}, {"Color": "Red"}]}]}"#,
        "null",
        "null",
    ));
    let lowered = lower::judge(&schema, &f).expect("disguise face lowers");
    let want = mana([0, 0, 0, 1, 0, 0], 1);
    assert_eq!(
        lowered.card.abilities,
        vec![Ability::Keyword(Keyword::Disguise(want))]
    );
}

/// CR 702.37a, 702.168a: a non-mana cost, `{X}` cost, or a non-null amount or
/// filter refuses `engine:mechanic <name>`.
#[test]
fn non_mana_cost_or_extra_fields_refuse_engine_mechanic() {
    let raw = mini_schema();
    let schema = Schema::new(&raw).expect("schema");

    // Non-mana cost part (pay life).
    let f_life = creature_face(&mech_node(
        "Morph",
        r#"{"parts": [{"Life": {"kind": "Constant", "args": 2}}]}"#,
        "null",
        "null",
    ));
    assert_eq!(
        lower::judge(&schema, &f_life).unwrap_err(),
        vec!["engine:mechanic Morph".to_owned()]
    );

    // Mana plus tap symbol.
    let f_tap = creature_face(&mech_node(
        "Morph",
        r#"{"parts": [{"Mana": [{"Generic": 1}]}, "TapSymbol"]}"#,
        "null",
        "null",
    ));
    assert_eq!(
        lower::judge(&schema, &f_tap).unwrap_err(),
        vec!["engine:mechanic Morph".to_owned()]
    );

    // `{X}` in morph cost.
    let f_x = creature_face(&mech_node(
        "Morph",
        r#"{"parts": [{"Mana": ["X", {"Color": "Green"}]}]}"#,
        "null",
        "null",
    ));
    assert_eq!(
        lower::judge(&schema, &f_x).unwrap_err(),
        vec!["engine:mechanic Morph".to_owned()]
    );

    // Non-null amount or filter refuses.
    let f_amount = creature_face(&mech_node(
        "Morph",
        r#"{"parts": [{"Mana": [{"Generic": 2}]}]}"#,
        r#"{"kind": "Constant", "args": 1}"#,
        "null",
    ));
    assert_eq!(
        lower::judge(&schema, &f_amount).unwrap_err(),
        vec!["engine:mechanic Morph".to_owned()]
    );

    let f_filter = creature_face(&mech_node(
        "Disguise",
        r#"{"parts": [{"Mana": [{"Generic": 2}]}]}"#,
        "null",
        r#"{"kind": "Any"}"#,
    ));
    assert_eq!(
        lower::judge(&schema, &f_filter).unwrap_err(),
        vec!["engine:mechanic Disguise".to_owned()]
    );
}

/// CR 702.37a, 702.168a: a creature with both `Morph` and `Disguise` keeps both
/// lowered keywords.
#[test]
fn creature_with_both_morph_and_disguise_keeps_both() {
    let raw = mini_schema();
    let schema = Schema::new(&raw).expect("schema");
    let morph = mech_node(
        "Morph",
        r#"{"parts": [{"Mana": [{"Generic": 2}, {"Color": "Green"}]}]}"#,
        "null",
        "null",
    );
    let disguise = mech_node(
        "Disguise",
        r#"{"parts": [{"Mana": [{"Generic": 1}, {"Color": "Red"}]}]}"#,
        "null",
        "null",
    );
    let f = creature_face(&format!("{morph}, {disguise}"));
    let lowered = lower::judge(&schema, &f).expect("dual face lowers");
    assert_eq!(
        lowered.card.abilities,
        vec![
            Ability::Keyword(Keyword::Morph(mana([0, 0, 0, 0, 1, 0], 2))),
            Ability::Keyword(Keyword::Disguise(mana([0, 0, 0, 1, 0, 0], 1))),
        ]
    );
}
