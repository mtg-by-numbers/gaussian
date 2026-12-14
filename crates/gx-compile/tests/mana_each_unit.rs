//! Per-unit mana colour choice (`ManaChoiceTiming::EachUnit`, CR 106.1):
//! "Add N mana in any combination of colors" (unrestricted and subtype-restricted)
//! lowers and compiles into a single mana ability with `N` `CHOOSE_VALUE` ops.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_prog::op::Opcode;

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

fn each_unit_card(restriction: &str) -> String {
    format!(
        r#"{{
            "characteristics": {{
                "card_types": ["Artifact"],
                "mana_cost": [{{"Generic": 2}}],
                "subtypes": [],
                "supertypes": []
            }},
            "abilities": [{{
                "kind": "Activated",
                "args": {{
                    "announcement": {{"modes": null, "targets": []}},
                    "body": {{
                        "instructions": [{{
                            "kind": "Effect",
                            "args": {{
                                "result": 4294967295,
                                "operation": {{
                                    "kind": "AddMana",
                                    "args": {{
                                        "mana": {{
                                            "Repeat": {{
                                                "amount": {{"args": 2, "kind": "Constant"}},
                                                "choice": "EachUnit",
                                                "production": {{
                                                    "ChooseOne": [
                                                        {{"Amount": {{"amount": {{"args": 1, "kind": "Constant"}}, "color": "White"}}}},
                                                        {{"Amount": {{"amount": {{"args": 1, "kind": "Constant"}}, "color": "Blue"}}}},
                                                        {{"Amount": {{"amount": {{"args": 1, "kind": "Constant"}}, "color": "Black"}}}},
                                                        {{"Amount": {{"amount": {{"args": 1, "kind": "Constant"}}, "color": "Red"}}}},
                                                        {{"Amount": {{"amount": {{"args": 1, "kind": "Constant"}}, "color": "Green"}}}}
                                                    ]
                                                }}
                                            }}
                                        }},
                                        "players": {{"args": {{"kind": "AbilityController"}}, "kind": "One"}},
                                        "restriction": {restriction}
                                    }}
                                }}
                            }}
                        }}]
                    }},
                    "cost": {{"parts": [{{"Mana": [{{"Generic": 1}}]}}, "TapSymbol"]}},
                    "limits": {{"activators": null, "condition": null, "keyword": null, "modifiers": [], "once": false, "once_each_turn": false, "sorcery": false}},
                    "origin": "Ordinary"
                }}
            }}]
        }}"#
    )
}

#[test]
fn restricted_and_unrestricted_each_unit_compile_to_two_choose_values() {
    for restriction in [
        "null",
        r#"{"Either":[{"CastSpell":{"args":"Dragon","kind":"Subtype"}},{"ActivateAbility":{"permanents_only":true,"sources":{"args":"Dragon","kind":"Subtype"}}}]}"#,
    ] {
        let rec = face_rec(&each_unit_card(restriction));
        let ir = lower::lower(&rec).expect("lowers");
        let st = Subtypes::default();
        let row = layout::compile(&ir, &st).expect("compiles");
        assert_eq!(row.abilities.len(), 1);
        let ab = &row.abilities[0];
        assert!(ab.mana, "should remain a mana ability");
        let chooses = ab
            .ops
            .iter()
            .filter(|o| o.opcode == Opcode::ChooseValue as u8)
            .count();
        assert_eq!(
            chooses, 2,
            "expected 2 CHOOSE_VALUE ops for 2 EachUnit mana"
        );
    }
}
