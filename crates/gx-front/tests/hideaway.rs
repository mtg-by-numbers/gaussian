//! Hideaway and playing the hidden card (CR 702.75a, 607.2a, 305.3, 118.9):
//! `Hideaway N` lowers to an enters trigger whose body is
//! `Library::Hideaway`, and the activated ability's `PlayCards` with
//! `action: Either` and the one card exiled with the source lowers to
//! `Effect::PlayHidden`. Any other `Either` still refuses by shape.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{Filter, ObjRef, Zone};
use gx_ir::library::Library;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// The `PlayCards` arguments of the hidden card: `action: Either` over the
/// one card exiled with the source (CR 607.2a, 406.3a).
const HIDDEN_CARD: &str = r#"{
    "action": "Either",
    "actor": {"kind": "One", "args": {"kind": "AbilityController"}},
    "cards": {
        "kind": "One",
        "args": {
            "kind": "Query",
            "args": {
                "index": 0,
                "objects": {
                    "kind": "Zone",
                    "args": {
                        "kind": "Card",
                        "scope": {"Shared": "Exile"},
                        "filter": {"kind": "ExiledWith", "args": {"kind": "Source"}}
                    }
                }
            }
        }
    },
    "count": {"Exactly": {"kind": "Constant", "args": 1}},
    "group": null,
    "terms": {"cast_filter": null, "condition": null, "cost": "Free", "during": null, "effects": [], "face_down": null, "flash": false, "into_exile": false, "limit": null, "may_look": false, "spend_as": null, "then": null}
}"#;

/// A land with Hideaway 4 and the activated ability that plays the hidden
/// card: `{2}, {T}: You may play the exiled card without paying its mana
/// cost if creatures you control have total power 10 or greater.`
fn hideaway_land(play_args: &str) -> String {
    format!(
        r#"{{
            "characteristics": {{
                "card_types": ["Land"],
                "supertypes": [],
                "subtypes": ["Town"],
                "mana_cost": null
            }},
            "abilities": [
                {{
                    "kind": "WithPresentation",
                    "args": {{
                        "label": null,
                        "reminder": true,
                        "ability": {{
                            "kind": "Mechanic",
                            "args": {{
                                "amount": {{"kind": "Constant", "args": 4}},
                                "cost": null,
                                "filter": null,
                                "mechanic": "Hideaway"
                            }}
                        }}
                    }}
                }},
                {{
                    "kind": "Activated",
                    "args": {{
                        "announcement": {{"modes": null, "targets": []}},
                        "body": {{
                            "instructions": [{{
                                "kind": "If",
                                "args": {{
                                    "condition": {{
                                        "kind": "Compare",
                                        "args": {{
                                            "left": {{
                                                "kind": "Aggregate",
                                                "args": {{
                                                    "aggregation": "Sum",
                                                    "property": "Power",
                                                    "objects": {{
                                                        "kind": "Zone",
                                                        "args": {{
                                                            "kind": "Permanent",
                                                            "scope": {{"Shared": "Battlefield"}},
                                                            "filter": {{
                                                                "kind": "AllOf",
                                                                "args": [
                                                                    {{"kind": "CardType", "args": "Creature"}},
                                                                    {{"kind": "ControlledBy", "args": {{"kind": "One", "args": {{"kind": "AbilityController"}}}}}}
                                                                ]
                                                            }}
                                                        }}
                                                    }}
                                                }}
                                            }},
                                            "test": {{
                                                "kind": "Compare",
                                                "args": {{
                                                    "comparison": "GreaterOrEqual",
                                                    "value": {{"kind": "Constant", "args": 10}}
                                                }}
                                            }}
                                        }}
                                    }},
                                    "otherwise": {{"instructions": []}},
                                    "then": {{
                                        "instructions": [{{
                                            "kind": "Optional",
                                            "args": {{
                                                "decider": {{"kind": "AbilityController"}},
                                                "body": {{
                                                    "instructions": [{{
                                                        "kind": "Effect",
                                                        "args": {{
                                                            "operation": {{
                                                                "kind": "PlayCards",
                                                                "args": {play_args}
                                                            }},
                                                            "result": 4294967295
                                                        }}
                                                    }}]
                                                }}
                                            }}
                                        }}]
                                    }}
                                }}
                            }}]
                        }},
                        "cost": {{
                            "parts": [
                                {{"Mana": [{{"Generic": 2}}]}},
                                "TapSymbol"
                            ]
                        }},
                        "limits": {{
                            "activators": null,
                            "condition": null,
                            "keyword": null,
                            "modifiers": [],
                            "once": false,
                            "once_each_turn": false,
                            "sorcery": false
                        }},
                        "origin": "Ordinary"
                    }}
                }}
            ]
        }}"#
    )
}

fn face_rec(card_json: &str) -> FaceRec {
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Hollowroot Ford".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json(card_json),
    }
}

/// A spell whose whole body is an `Optional` around one `PlayCards`.
fn spell(play_args: &str) -> String {
    format!(
        r#"{{
            "characteristics": {{
                "card_types": ["Sorcery"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{{"Generic": 1}}]
            }},
            "abilities": [{{
                "kind": "Spell",
                "args": {{
                    "announcement": {{"modes": null, "targets": []}},
                    "body": {{
                        "instructions": [{{
                            "kind": "Optional",
                            "args": {{
                                "decider": {{"kind": "AbilityController"}},
                                "body": {{
                                    "instructions": [{{
                                        "kind": "Effect",
                                        "args": {{
                                            "operation": {{"kind": "PlayCards", "args": {play_args}}},
                                            "result": 4294967295
                                        }}
                                    }}]
                                }}
                            }}
                        }}]
                    }}
                }}
            }}]
        }}"#
    )
}

#[test]
fn hideaway_lowers_to_an_enters_trigger_over_the_library() {
    let card =
        lower::lower(&face_rec(&hideaway_land(HIDDEN_CARD))).expect("a Hideaway card lowers");
    let Ability::Triggered { event, body } = &card.abilities[0] else {
        panic!("the mechanic lowers to a triggered ability");
    };
    assert_eq!(
        event,
        &TriggerEvent::ZoneChange {
            from: None,
            to: Zone::Battlefield,
            objects: Filter::SameObject(ObjRef::Source),
        }
    );
    assert_eq!(
        body,
        &Body {
            targets: Vec::new(),
            effects: vec![Effect::Library(Box::new(Library::Hideaway {
                n: 4,
                link: 0
            }))],
            ..Default::default()
        }
    );
}

#[test]
fn the_hidden_card_play_lowers_to_play_hidden() {
    let card = lower::lower(&face_rec(&spell(HIDDEN_CARD))).expect("the hidden card play lowers");
    let Ability::Spell(body) = &card.abilities[0] else {
        panic!("expected a spell ability");
    };
    assert_eq!(
        body.effects,
        vec![Effect::May(vec![Effect::PlayHidden { link: 0 }])]
    );
}

#[test]
fn another_either_shape_still_refuses_by_shape() {
    let other = HIDDEN_CARD.replace(
        r#""filter": {"kind": "ExiledWith", "args": {"kind": "Source"}}"#,
        r#""filter": {"kind": "CardType", "args": "Creature"}"#,
    );
    assert_eq!(
        lower::lower(&face_rec(&spell(&other))).err().as_deref(),
        Some("shape:play cards action")
    );
}
