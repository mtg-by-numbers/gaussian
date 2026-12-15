//! Compilation of `BestowX` cards (CR 702.103a, 702.103b, 107.3a):
//! `gx_compile::bestow::keyword` keeps `m.x` on `Bestow`, and `bestow::face`
//! copies `b.x` onto face 1 (`face.x`) so casting the bestowed Aura announces
//! and pays `{X}`. Invented cards only.

gx_alloc::install!();

use gx_compile::bestow::{self, Bestow};
use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, types};
use gx_compile::mech::attach;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::card::{Card, Layout};
use gx_ir::cost::ManaCost;
use gx_ir::filter::CardType;
use gx_ir::keyword::Keyword;

fn moss_serpent_ir() -> Card {
    let raw = r#"{
      "characteristics": {
        "card_types": ["Enchantment", "Creature"],
        "supertypes": [],
        "subtypes": ["Serpent"],
        "color_indicator": [],
        "mana_cost": ["X", {"Color": "Green"}],
        "power_toughness": [0, 0]
      },
      "abilities": [
        {
          "kind": "WithPresentation",
          "args": {
            "ability": {
              "kind": "Mechanic",
              "args": {
                "mechanic": "BestowX",
                "cost": {"parts": [{"Mana": ["X", {"Color": "Green"}, {"Color": "Green"}]}]},
                "amount": null,
                "filter": null
              }
            },
            "label": null,
            "reminder": true
          }
        },
        {"kind": "Keyword", "args": {"kind": "Reach"}},
        {"kind": "Keyword", "args": {"kind": "Trample"}},
        {
          "kind": "Replacement",
          "args": {
            "active": "SourceEntering",
            "event": {"Enter": {"objects": {"kind": "SameObject", "args": {"kind": "Source"}}}},
            "body": {
              "instructions": [{
                "kind": "Effect",
                "args": {
                  "result": 4294967295,
                  "operation": {
                    "kind": "ModifyEvent",
                    "args": {
                      "change": {
                        "AddCounters": {
                          "amount": {"kind": "CastX", "args": {"kind": "Source"}},
                          "kind": {"PowerToughness": [1, 1]}
                        }
                      }
                    }
                  }
                }
              }]
            }
          }
        },
        {
          "kind": "Static",
          "args": {
            "kind": "Ordinary",
            "affected": {"Objects": {"kind": "One", "args": {"kind": "AttachedTo", "args": {"kind": "Source"}}}},
            "changes": [
              {
                "kind": "Pump",
                "args": {
                  "power": {
                    "kind": "CountCounters",
                    "args": {
                      "information": "CurrentOrLastKnown",
                      "kind": {"PowerToughness": [1, 1]},
                      "recipients": {"kind": "Objects", "args": {"kind": "One", "args": {"kind": "Source"}}}
                    }
                  },
                  "toughness": {
                    "kind": "CountCounters",
                    "args": {
                      "information": "CurrentOrLastKnown",
                      "kind": {"PowerToughness": [1, 1]},
                      "recipients": {"kind": "Objects", "args": {"kind": "One", "args": {"kind": "Source"}}}
                    }
                  }
                }
              },
              {"kind": "GrantKeyword", "args": {"kind": "Reach"}},
              {"kind": "GrantKeyword", "args": {"kind": "Trample"}}
            ]
          }
        }
      ]
    }"#;
    let face = FaceRec {
        oracle_id: "00000000-0000-4000-8000-000000000002".into(),
        name: "Moss Serpent".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json::parse(raw.as_bytes()).expect("JSON parses"),
    };
    lower::lower(&face).expect("Moss Serpent lowers")
}

#[test]
fn bestow_x_compiles_with_x_on_bestowed_face() {
    let card = moss_serpent_ir();
    assert_eq!(
        gx_front::lower::mech::kw3::bestow::layout(&card),
        Layout::Bestow
    );
    let st = Subtypes::default();
    let row = layout::compile(&card, &st).expect("face 0 compiles");
    assert_eq!(row.x, 1, "printed cost {{X}}{{G}} has one X");
    assert_eq!(
        row.bestow,
        Some(Bestow {
            cost: [0, 0, 0, 0, 2, 0, 0, 0],
            flex: Vec::new(),
            x: 1,
        })
    );
    let entry = row.enter.entry();
    assert!(entry.any(), "enters with X +1/+1 counters");
    assert_eq!(entry.counter(0, 3), Some((1, 3)));
    assert_eq!(row.statics.len(), 1);
    assert_eq!(row.statics[0].parts.len(), 3);

    let face1 = bestow::face(&row, &st)
        .expect("face 1 compiles")
        .expect("has bestowed face");
    assert_eq!(
        face1.cost,
        [0, 0, 0, 0, 2, 0, 0, 0],
        "bestow pips {{G}}{{G}}"
    );
    assert_eq!(face1.x, 1, "bestow face keeps X=1");
    assert_eq!(face1.mana_value, 1, "CR 202.3: printed MV stays");
    assert_eq!(
        face1.types,
        types::ENCHANTMENT,
        "Aura enchantment, not creature"
    );
    assert_eq!(face1.subtypes[0], st.id("Aura").unwrap());
    assert_eq!(face1.mech.attach, attach::AURA);
    assert_eq!(face1.mech.enchant, types::CREATURE);
    assert_eq!(face1.targets.len(), 1);
}

#[test]
fn bestow_x_copies_exact_x_count_independent_of_face_zero() {
    let card = Card {
        types: vec![CardType::Enchantment, CardType::Creature],
        subtypes: vec!["Serpent".into()],
        cost: Some(ManaCost {
            pips: [0, 0, 0, 0, 1, 0],
            generic: 1,
            ..ManaCost::default()
        }),
        pt: Some((2, 2)),
        abilities: vec![Ability::Keyword(Keyword::Bestow(ManaCost {
            pips: [0, 0, 0, 0, 1, 0],
            x: 2,
            ..ManaCost::default()
        }))],
        ..Card::default()
    };
    let st = Subtypes::default();
    let row = layout::compile(&card, &st).expect("face 0 compiles");
    assert_eq!(row.x, 0);
    let face1 = bestow::face(&row, &st)
        .expect("face 1 compiles")
        .expect("has bestowed face");
    assert_eq!(face1.x, 2, "face 1 takes the bestow cost's two X symbols");
}
