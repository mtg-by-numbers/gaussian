//! `Layout::prototype` lowering (CR 719.1, 719.2, 719.5): a prototype face
//! lowers to a `Card` holding one `Ability::Prototype { cost, power, toughness }`
//! beside its normal printed characteristics and other abilities.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::ir::ability::Ability;
use gx_front::ir::card::Layout;
use gx_front::ir::cost::ManaCost;
use gx_front::ir::keyword::Keyword;
use gx_front::json::{self, Value};
use gx_front::lower;
use gx_front::ogram::FaceRec;

/// Minimal schema matching `schema-239.json` for Prototype faces and keywords.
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
                                ["Prototype", {"Named": [
                                    ["mana", {"Vec": {"Named": "ManaSymbol"}}],
                                    ["power", {"Named": "i32"}],
                                    ["toughness", {"Named": "i32"}]
                                ]}],
                                ["Keyword", {"Tuple": [{"Named": "Keyword"}]}]
                            ]
                        }
                    },
                    "ManaSymbol": {
                        "Enum": {
                            "adjacent": false,
                            "variants": [
                                ["Generic", {"Tuple": [{"Named": "u32"}]}],
                                ["Color", {"Tuple": [{"Named": "ManaColor"}]}],
                                ["Snow", "Unit"],
                                ["Rainbow", "Unit"],
                                ["X", "Unit"]
                            ]
                        }
                    },
                    "Keyword": {
                        "Enum": {
                            "adjacent": true,
                            "variants": [
                                ["Deathtouch", "Unit"],
                                ["Haste", "Unit"]
                            ]
                        }
                    }
                }
            }
        }"#,
    )
    .expect("schema parses")
}

fn face(layout: &str, printed_pt: &str, card_json: &str) -> FaceRec {
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000719".into(),
        name: "Stub Prototype".into(),
        pool: true,
        layout: layout.into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: printed_pt.into(),
        meld: None,
        card: json::parse(card_json.as_bytes()).expect("card json parses"),
    }
}

fn stub_prototype_json(mana_json: &str) -> String {
    format!(
        r#"{{
            "characteristics": {{
                "card_types": ["Artifact", "Creature"],
                "supertypes": [],
                "subtypes": ["Construct"],
                "color_indicator": [],
                "mana_cost": [{{"Generic": 6}}],
                "power_toughness": [5, 4]
            }},
            "abilities": [
                {{
                    "kind": "WithPresentation",
                    "args": {{
                        "ability": {{
                            "kind": "Prototype",
                            "args": {{
                                "mana": {mana_json},
                                "power": 1,
                                "toughness": 1
                            }}
                        }},
                        "label": null,
                        "reminder": true
                    }}
                }},
                {{
                    "kind": "Keyword",
                    "args": {{"kind": "Deathtouch"}}
                }}
            ]
        }}"#
    )
}

#[test]
fn prototype_face_lowers_with_cost_pt_and_keywords() {
    let raw = mini_schema();
    let schema = Schema::new(&raw).expect("schema");
    let f = face(
        "prototype",
        "Known",
        &stub_prototype_json(r#"[{"Generic": 1}, {"Color": "Black"}]"#),
    );
    let lowered = lower::judge(&schema, &f).expect("prototype face lowers");
    assert_eq!(lowered.layout, Layout::Prototype);
    assert_eq!(
        lowered.card.cost,
        Some(ManaCost {
            generic: 6,
            ..ManaCost::default()
        })
    );
    assert_eq!(lowered.card.pt, Some((5, 4)));

    let mut proto_cost = ManaCost {
        generic: 1,
        ..ManaCost::default()
    };
    proto_cost.pips[2] = 1; // B
    assert!(lowered.card.abilities.contains(&Ability::Prototype {
        cost: proto_cost,
        power: 1,
        toughness: 1,
    }));
    assert!(
        lowered
            .card
            .abilities
            .contains(&Ability::Keyword(Keyword::Deathtouch))
    );
}

#[test]
fn prototype_unreadable_mana_refuses_by_named_kind() {
    let raw = mini_schema();
    let schema = Schema::new(&raw).expect("schema");

    // Non-array mana node (not caught as an enum kind by schema walk) refuses
    // in lowering with `engine:prototype cost`, never panics.
    let f_null = face("prototype", "Known", &stub_prototype_json("null"));
    assert_eq!(
        lower::judge(&schema, &f_null).unwrap_err(),
        vec!["engine:prototype cost".to_owned()]
    );

    // Unreadable element inside the mana array refuses with `engine:prototype cost`.
    let f_bad_elem = face("prototype", "Known", &stub_prototype_json("[42]"));
    assert_eq!(
        lower::judge(&schema, &f_bad_elem).unwrap_err(),
        vec!["engine:prototype cost".to_owned()]
    );

    // Unsupported mana symbol refuses with `engine:prototype cost` in direct lowering.
    let f_rainbow = face("prototype", "Known", &stub_prototype_json(r#"["Rainbow"]"#));
    assert_eq!(lower::lower(&f_rainbow).unwrap_err(), "engine:prototype cost");
}

#[test]
fn other_non_normal_layout_and_malformed_prototype_refuse() {
    let raw = mini_schema();
    let schema = Schema::new(&raw).expect("schema");

    // Another non-normal layout still refuses (e.g. a non-Class card with layout `class`).
    let f_class = face(
        "class",
        "Known",
        &stub_prototype_json(r#"[{"Generic": 1}, {"Color": "Black"}]"#),
    );
    assert_eq!(
        lower::judge(&schema, &f_class).unwrap_err(),
        vec!["Layout::class".to_owned()]
    );

    // Prototype layout without a creature type refuses.
    let non_creature = r#"{
        "characteristics": {
            "card_types": ["Artifact"],
            "supertypes": [],
            "subtypes": [],
            "color_indicator": [],
            "mana_cost": [{"Generic": 6}],
            "power_toughness": null
        },
        "abilities": [{
            "kind": "Prototype",
            "args": {
                "mana": [{"Generic": 1}, {"Color": "Black"}],
                "power": 1,
                "toughness": 1
            }
        }]
    }"#;
    let f_non_creature = face("prototype", "Absent", non_creature);
    assert_eq!(
        lower::judge(&schema, &f_non_creature).unwrap_err(),
        vec!["Layout::prototype".to_owned()]
    );

    // Prototype layout with zero Prototype abilities refuses.
    let no_proto = r#"{
        "characteristics": {
            "card_types": ["Artifact", "Creature"],
            "supertypes": [],
            "subtypes": ["Construct"],
            "color_indicator": [],
            "mana_cost": [{"Generic": 6}],
            "power_toughness": [5, 4]
        },
        "abilities": [{"kind": "Keyword", "args": {"kind": "Deathtouch"}}]
    }"#;
    let f_no_proto = face("prototype", "Known", no_proto);
    assert_eq!(
        lower::judge(&schema, &f_no_proto).unwrap_err(),
        vec!["Layout::prototype".to_owned()]
    );

    // Prototype layout with two Prototype abilities refuses.
    let two_proto = r#"{
        "characteristics": {
            "card_types": ["Artifact", "Creature"],
            "supertypes": [],
            "subtypes": ["Construct"],
            "color_indicator": [],
            "mana_cost": [{"Generic": 6}],
            "power_toughness": [5, 4]
        },
        "abilities": [
            {
                "kind": "Prototype",
                "args": {"mana": [{"Generic": 1}, {"Color": "Black"}], "power": 1, "toughness": 1}
            },
            {
                "kind": "Prototype",
                "args": {"mana": [{"Generic": 2}, {"Color": "Red"}], "power": 2, "toughness": 2}
            }
        ]
    }"#;
    let f_two_proto = face("prototype", "Known", two_proto);
    assert_eq!(
        lower::judge(&schema, &f_two_proto).unwrap_err(),
        vec!["Layout::prototype".to_owned()]
    );
}
