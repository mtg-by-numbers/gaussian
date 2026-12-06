//! Battlefield entry-grant lowering (`gx_front::lower::enter`, CR 614.1c, 614.12):
//! a permanent's replacement on how other permanents its controller puts onto
//! the battlefield enter with counters (fixed amount or count of battlefield
//! permanents taken before the batch). Other battlefield replacements keep
//! their `ReplacementActive::Battlefield` / `Ability::Replacement` refusals.
//!
//! All samples are hand-written JSON literals in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::ir::ability::Ability;
use gx_front::ir::effect::Counter;
use gx_front::ir::enter::Grant;
use gx_front::ir::filter::{CardType, Filter, ObjSet, Relation, Zone};
use gx_front::ir::value::Value as Num;
use gx_front::json::{self, Value};
use gx_front::lower::{self, ability, enter};
use gx_front::ogram::FaceRec;

/// Minimal schema matching `schema-235.json` for `Replacement` abilities and
/// the filter/expression nodes entry grants use.
fn mini_schema() -> Value {
    json::parse(
        br#"{
            "schema": {
                "types": {
                    "Ability": {
                        "Enum": {
                            "adjacent": true,
                            "variants": [
                                ["Replacement", {"Named": [
                                    ["active", {"Named": "ReplacementActive"}],
                                    ["event", {"Named": "ReplacementEvent"}],
                                    ["body", {"Named": "Program"}]
                                ]}],
                                ["Keyword", {"Tuple": [{"Named": "Keyword"}]}]
                            ]
                        }
                    },
                    "ReplacementActive": {
                        "Enum": {
                            "adjacent": false,
                            "variants": [
                                ["Battlefield", "Unit"],
                                ["SourceEntering", "Unit"]
                            ]
                        }
                    },
                    "ReplacementEvent": {
                        "Enum": {
                            "adjacent": false,
                            "variants": [
                                ["Enter", {"Named": [["objects", {"Named": "ObjectFilter"}]]}],
                                ["ZoneChange", {"Named": [["objects", {"Named": "ObjectFilter"}]]}]
                            ]
                        }
                    },
                    "Program": {
                        "Struct": {"Named": [["instructions", {"Vec": {"Named": "Instruction"}}]]}
                    },
                    "Instruction": {
                        "Enum": {
                            "adjacent": true,
                            "variants": [
                                ["Effect", {"Named": [
                                    ["result", {"Named": "u32"}],
                                    ["operation", {"Named": "Operation"}]
                                ]}]
                            ]
                        }
                    },
                    "Operation": {
                        "Enum": {
                            "adjacent": true,
                            "variants": [
                                ["ModifyEvent", {"Named": [["change", {"Named": "EventChange"}]]}]
                            ]
                        }
                    },
                    "EventChange": {
                        "Enum": {
                            "adjacent": false,
                            "variants": [
                                ["SetTapped", {"Tuple": [{"Named": "bool"}]}],
                                ["AddCounters", {"Named": [
                                    ["kind", {"Named": "CounterKind"}],
                                    ["amount", {"Named": "Expr"}]
                                ]}]
                            ]
                        }
                    },
                    "CounterKind": {
                        "Enum": {
                            "adjacent": false,
                            "variants": [
                                ["PowerToughness", {"Tuple": [{"Named": "i32"}, {"Named": "i32"}]}],
                                ["Named", {"Tuple": [{"Named": "String"}]}]
                            ]
                        }
                    },
                    "Expr": {
                        "Enum": {
                            "adjacent": true,
                            "variants": [
                                ["Constant", {"Tuple": [{"Named": "i64"}]}],
                                ["CountObjects", {"Tuple": [{"Named": "ObjectSet"}]}]
                            ]
                        }
                    },
                    "ObjectSet": {
                        "Enum": {
                            "adjacent": true,
                            "variants": [
                                ["Zone", {"Named": [
                                    ["kind", {"Named": "ObjectKind"}],
                                    ["scope", {"Named": "ZoneScope"}],
                                    ["filter", {"Named": "ObjectFilter"}]
                                ]}]
                            ]
                        }
                    },
                    "ObjectKind": {
                        "Enum": {
                            "adjacent": false,
                            "variants": [
                                ["Any", "Unit"],
                                ["Permanent", "Unit"],
                                ["Card", "Unit"]
                            ]
                        }
                    },
                    "ZoneScope": {
                        "Enum": {
                            "adjacent": false,
                            "variants": [
                                ["Shared", {"Tuple": [{"Named": "EventZone"}]}],
                                ["Players", {"Named": [
                                    ["zone", {"Named": "EventZone"}],
                                    ["players", {"Named": "PlayerSet"}]
                                ]}]
                            ]
                        }
                    },
                    "ObjectFilter": {
                        "Enum": {
                            "adjacent": true,
                            "variants": [
                                ["Any", "Unit"],
                                ["AllOf", {"Tuple": [{"Vec": {"Named": "ObjectFilter"}}]}],
                                ["Not", {"Tuple": [{"Named": "ObjectFilter"}]}],
                                ["CardType", {"Tuple": [{"Named": "CardType"}]}],
                                ["Subtype", {"Tuple": [{"Named": "SubType"}]}],
                                ["ControlledBy", {"Tuple": [{"Named": "PlayerSet"}]}],
                                ["SameObject", {"Tuple": [{"Named": "ObjectRef"}]}]
                            ]
                        }
                    },
                    "ObjectRef": {
                        "Enum": {
                            "adjacent": true,
                            "variants": [
                                ["Source", "Unit"],
                                ["EventSubject", "Unit"]
                            ]
                        }
                    },
                    "PlayerSet": {
                        "Enum": {
                            "adjacent": true,
                            "variants": [
                                ["One", {"Tuple": [{"Named": "PlayerRef"}]}]
                            ]
                        }
                    },
                    "PlayerRef": {
                        "Enum": {
                            "adjacent": true,
                            "variants": [
                                ["AbilityController", "Unit"]
                            ]
                        }
                    },
                    "Keyword": {
                        "Enum": {
                            "adjacent": true,
                            "variants": [
                                ["Flying", "Unit"]
                            ]
                        }
                    }
                }
            }
        }"#,
    )
    .expect("schema parses")
}

fn face_with(ability_json: &str) -> FaceRec {
    let card_json = format!(
        r#"{{
            "characteristics": {{
                "card_types": ["Creature"],
                "supertypes": [],
                "subtypes": ["Seraph"],
                "color_indicator": [],
                "mana_cost": [{{"Generic": 1}}, {{"Color": "White"}}],
                "power_toughness": [2, 2]
            }},
            "abilities": [{ability_json}]
        }}"#
    );
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000614".into(),
        name: "Stub Herald".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        card: json::parse(card_json.as_bytes()).expect("card json parses"),
    }
}

const SERAPH_COUNT_GRANT: &str = r#"{"kind":"Replacement","args":{"active":"Battlefield",
  "event":{"Enter":{"objects":{"kind":"AllOf","args":[{"kind":"Subtype","args":"Seraph"},
    {"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}},
    {"kind":"Not","args":{"kind":"SameObject","args":{"kind":"Source"}}}]}}},
  "body":{"instructions":[{"kind":"Effect","args":{"result":4294967295,"operation":{"kind":"ModifyEvent",
    "args":{"change":{"AddCounters":{"kind":{"PowerToughness":[1,1]},"amount":{"kind":"CountObjects",
      "args":{"kind":"Zone","args":{"kind":"Permanent","scope":{"Shared":"Battlefield"},
        "filter":{"kind":"AllOf","args":[{"kind":"Subtype","args":"Seraph"},
          {"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}},
          {"kind":"Not","args":{"kind":"SameObject","args":{"kind":"EventSubject"}}}]}}}}}}}}}}]}}}"#;

const FIXED_TWO_GRANT: &str = r#"{"kind":"Replacement","args":{"active":"Battlefield",
  "event":{"Enter":{"objects":{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},
    {"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}},
    {"kind":"Not","args":{"kind":"SameObject","args":{"kind":"Source"}}}]}}},
  "body":{"instructions":[{"kind":"Effect","args":{"result":4294967295,"operation":{"kind":"ModifyEvent",
    "args":{"change":{"AddCounters":{"kind":{"PowerToughness":[1,1]},"amount":{"kind":"Constant","args":2}}}}}}}]}}}"#;

const TWO_INSTRUCTIONS_REPLACEMENT: &str = r#"{"kind":"Replacement","args":{"active":"Battlefield",
  "event":{"Enter":{"objects":{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},
    {"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}]}}},
  "body":{"instructions":[
    {"kind":"Effect","args":{"result":4294967295,"operation":{"kind":"ModifyEvent",
      "args":{"change":{"AddCounters":{"kind":{"PowerToughness":[1,1]},"amount":{"kind":"Constant","args":1}}}}}}},
    {"kind":"Effect","args":{"result":4294967295,"operation":{"kind":"ModifyEvent",
      "args":{"change":{"SetTapped":true}}}}}
  ]}}}"#;

const ZONE_CHANGE_REPLACEMENT: &str = r#"{"kind":"Replacement","args":{"active":"Battlefield",
  "event":{"ZoneChange":{"objects":{"kind":"CardType","args":"Creature"}}},
  "body":{"instructions":[{"kind":"Effect","args":{"result":4294967295,"operation":{"kind":"ModifyEvent",
    "args":{"change":{"AddCounters":{"kind":{"PowerToughness":[1,1]},"amount":{"kind":"Constant","args":1}}}}}}}]}}}"#;

/// CR 614.1c, 614.12: battlefield entry grant scaling by a battlefield subtype count lowers.
#[test]
fn battlefield_entry_grant_count_lowers() {
    let raw = mini_schema();
    let schema = Schema::new(&raw).expect("schema");
    let f = face_with(SERAPH_COUNT_GRANT);
    let lowered = lower::judge(&schema, &f).expect("seraph count entry grant lowers");
    assert_eq!(lowered.card.abilities.len(), 1);
    let Ability::Enter(entry) = &lowered.card.abilities[0] else {
        panic!(
            "expected Ability::Enter, got {:?}",
            lowered.card.abilities[0]
        );
    };
    assert!(!entry.tapped);
    assert!(entry.tapped_if.is_none());
    assert!(entry.counters.is_empty());
    assert_eq!(
        entry.grants,
        vec![Grant {
            who: Filter::AllOf(vec![
                Filter::Subtype("Seraph".into()),
                Filter::Controller(Relation::You),
            ]),
            counter: Counter::PlusOne,
            amount: Num::Count(Box::new(ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter: Filter::AllOf(vec![
                    Filter::Permanent,
                    Filter::AllOf(vec![
                        Filter::Subtype("Seraph".into()),
                        Filter::Controller(Relation::You),
                    ]),
                ]),
            })),
        }]
    );
}

/// CR 614.1c: fixed-amount battlefield entry grant lowers.
#[test]
fn battlefield_entry_grant_fixed_lowers() {
    let raw = mini_schema();
    let schema = Schema::new(&raw).expect("schema");
    let f = face_with(FIXED_TWO_GRANT);
    let lowered = lower::judge(&schema, &f).expect("fixed entry grant lowers");
    assert_eq!(lowered.card.abilities.len(), 1);
    let Ability::Enter(entry) = &lowered.card.abilities[0] else {
        panic!(
            "expected Ability::Enter, got {:?}",
            lowered.card.abilities[0]
        );
    };
    assert_eq!(
        entry.grants,
        vec![Grant {
            who: Filter::AllOf(vec![
                Filter::Type(CardType::Creature),
                Filter::Controller(Relation::You),
            ]),
            counter: Counter::PlusOne,
            amount: Num::Fixed(2),
        }]
    );
}

/// Other battlefield replacements (two instructions, non-Enter event) keep their
/// `ReplacementActive::Battlefield` and `Ability::Replacement` refusals, and
/// unsupported grant amounts refuse `shape:entry grant`.
#[test]
fn other_battlefield_replacements_keep_refusals() {
    let raw = mini_schema();
    let schema = Schema::new(&raw).expect("schema");

    let two_ab = json::parse(TWO_INSTRUCTIONS_REPLACEMENT.as_bytes()).expect("json");
    assert_eq!(
        ability::ability(&two_ab).unwrap_err(),
        "Ability::Replacement"
    );
    let two_err = lower::judge(&schema, &face_with(TWO_INSTRUCTIONS_REPLACEMENT)).unwrap_err();
    assert!(
        two_err.contains(&"ReplacementActive::Battlefield".to_owned()),
        "expected ReplacementActive::Battlefield, got {two_err:?}"
    );

    let zc_ab = json::parse(ZONE_CHANGE_REPLACEMENT.as_bytes()).expect("json");
    assert_eq!(
        ability::ability(&zc_ab).unwrap_err(),
        "Ability::Replacement"
    );
    let zc_err = lower::judge(&schema, &face_with(ZONE_CHANGE_REPLACEMENT)).unwrap_err();
    assert!(
        zc_err.contains(&"ReplacementActive::Battlefield".to_owned()),
        "expected ReplacementActive::Battlefield, got {zc_err:?}"
    );

    // Non-battlefield counted set refuses `shape:entry grant`.
    let gy_grant = json::parse(
        br#"{"kind":"Replacement","args":{"active":"Battlefield",
          "event":{"Enter":{"objects":{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},
            {"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}]}}},
          "body":{"instructions":[{"kind":"Effect","args":{"result":4294967295,"operation":{"kind":"ModifyEvent",
            "args":{"change":{"AddCounters":{"kind":{"PowerToughness":[1,1]},"amount":{"kind":"CountObjects",
              "args":{"kind":"Zone","args":{"kind":"Card","scope":{"Shared":"Graveyard"},
                "filter":{"kind":"CardType","args":"Creature"}}}}}}}}}}]}}}"#,
    )
    .expect("json");
    assert_eq!(
        ability::ability(&gy_grant).unwrap_err(),
        "shape:entry grant"
    );

    assert_eq!(enter::VERSION, "enter/5");
    assert!(!enter::KINDS.contains(&"ReplacementActive::Battlefield"));
}
