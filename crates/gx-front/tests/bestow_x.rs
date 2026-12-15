//! `BestowX` mechanic lowering (CR 702.103a, 107.3a): a bestow cost with `{X}`
//! lowers to `Keyword::Bestow` with `x > 0` and gives the creature card
//! `Layout::Bestow`. `Bestow` still requires `x == 0`, and `BestowX` refuses a
//! cost with no `{X}`. Invented JSON literals only.

gx_alloc::install!();

use gx_front::json::{self, Value};
use gx_front::lower;
use gx_front::lower::mech::kw3::bestow;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::card::Layout;
use gx_ir::cost::ManaCost;
use gx_ir::keyword::Keyword;

fn parse(s: &str) -> Value {
    json::parse(s.as_bytes()).expect("sample JSON parses")
}

fn bestow_face(mechanic: &str, bestow_mana: &str) -> FaceRec {
    let card = format!(
        r#"{{
          "characteristics": {{
            "card_types": ["Enchantment", "Creature"],
            "supertypes": [],
            "subtypes": ["Serpent"],
            "color_indicator": [],
            "mana_cost": ["X", {{"Color": "Green"}}],
            "power_toughness": [0, 0]
          }},
          "abilities": [
            {{
              "kind": "WithPresentation",
              "args": {{
                "ability": {{
                  "kind": "Mechanic",
                  "args": {{
                    "mechanic": "{mechanic}",
                    "cost": {{"parts": [{{"Mana": {bestow_mana}}}]}},
                    "amount": null,
                    "filter": null
                  }}
                }},
                "label": null,
                "reminder": true
              }}
            }},
            {{"kind": "Keyword", "args": {{"kind": "Reach"}}}},
            {{"kind": "Keyword", "args": {{"kind": "Trample"}}}},
            {{
              "kind": "Replacement",
              "args": {{
                "active": "SourceEntering",
                "event": {{"Enter": {{"objects": {{"kind": "SameObject", "args": {{"kind": "Source"}}}}}}}},
                "body": {{
                  "instructions": [{{
                    "kind": "Effect",
                    "args": {{
                      "result": 4294967295,
                      "operation": {{
                        "kind": "ModifyEvent",
                        "args": {{
                          "change": {{
                            "AddCounters": {{
                              "amount": {{"kind": "CastX", "args": {{"kind": "Source"}}}},
                              "kind": {{"PowerToughness": [1, 1]}}
                            }}
                          }}
                        }}
                      }}
                    }}
                  }}]
                }}
              }}
            }},
            {{
              "kind": "Static",
              "args": {{
                "kind": "Ordinary",
                "affected": {{"Objects": {{"kind": "One", "args": {{"kind": "AttachedTo", "args": {{"kind": "Source"}}}}}}}},
                "changes": [
                  {{
                    "kind": "Pump",
                    "args": {{
                      "power": {{
                        "kind": "CountCounters",
                        "args": {{
                          "information": "CurrentOrLastKnown",
                          "kind": {{"PowerToughness": [1, 1]}},
                          "recipients": {{"kind": "Objects", "args": {{"kind": "One", "args": {{"kind": "Source"}}}}}}
                        }}
                      }},
                      "toughness": {{
                        "kind": "CountCounters",
                        "args": {{
                          "information": "CurrentOrLastKnown",
                          "kind": {{"PowerToughness": [1, 1]}},
                          "recipients": {{"kind": "Objects", "args": {{"kind": "One", "args": {{"kind": "Source"}}}}}}
                        }}
                      }}
                    }}
                  }},
                  {{"kind": "GrantKeyword", "args": {{"kind": "Reach"}}}},
                  {{"kind": "GrantKeyword", "args": {{"kind": "Trample"}}}}
                ]
              }}
            }}
          ]
        }}"#
    );
    FaceRec {
        oracle_id: "00000000-0000-4000-8000-000000000001".into(),
        name: "Moss Serpent".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: parse(&card),
    }
}

#[test]
fn bestow_x_lowers_with_x_and_takes_bestow_layout() {
    let f = bestow_face(
        "BestowX",
        r#"["X", {"Color": "Green"}, {"Color": "Green"}]"#,
    );
    let card = lower::lower(&f).expect("BestowX card lowers");
    assert!(
        card.abilities
            .contains(&Ability::Keyword(Keyword::Bestow(ManaCost {
                pips: [0, 0, 0, 0, 2, 0],
                x: 1,
                ..ManaCost::default()
            }))),
        "expected Keyword::Bestow with X=1, G=2; got {:?}",
        card.abilities
    );
    assert_eq!(bestow::layout(&card), Layout::Bestow);
}

#[test]
fn bestow_x_without_x_and_plain_bestow_with_x_are_refused() {
    let no_x = bestow_face("BestowX", r#"[{"Generic": 2}, {"Color": "Green"}]"#);
    assert_eq!(
        lower::lower(&no_x).expect_err("BestowX without {X} refuses"),
        "engine:mechanic BestowX"
    );

    let plain_x = bestow_face("Bestow", r#"["X", {"Color": "Green"}, {"Color": "Green"}]"#);
    assert_eq!(
        lower::lower(&plain_x).expect_err("Bestow with {X} refuses"),
        "engine:mechanic Bestow"
    );
}
