//! Lowering and compilation for `KeywordAction::BecomeMonarch` (CR 726.2):
//! lowers to `Effect::BecomeMonarch` and compiles to `DESIGNATE seat, #0, #0`;
//! `KeywordAction::TakeInitiative` (CR 727.2) is the same with designation 1.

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
fn become_monarch_etb_lowers_and_compiles() {
    let f = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Creature"],
                "supertypes": [],
                "subtypes": ["Human", "Knight"],
                "mana_cost": [{"Generic": 3}, {"Color": "White"}],
                "power_toughness": [3, 3]
            },
            "abilities": [{
                "kind": "Triggered",
                "args": {
                    "announcement": {"modes": null, "targets": []},
                    "event": {"ZoneChange": {
                        "from": null,
                        "to": "Battlefield",
                        "objects": {"kind": "SameObject", "args": {"kind": "Source"}}
                    }},
                    "intervening_if": null,
                    "limits": {"per_turn": null, "total": null},
                    "body": {"instructions": [{
                        "kind": "Effect",
                        "args": {
                            "result": 4294967295,
                            "operation": {
                                "kind": "Keyword",
                                "args": {
                                    "action": "BecomeMonarch",
                                    "actor": {"kind": "One", "args": {"kind": "AbilityController"}}
                                }
                            }
                        }
                    }]}
                }
            }]
        }"#,
    );
    let card = lower::lower(&f).expect("become monarch lowers");
    let row = layout::compile(&card, &Subtypes::default()).expect("become monarch compiles");
    assert_eq!(row.triggers.len(), 1);
    let want = assemble_text("DESIGNATE ctx.controller, #0, #0\nRET").expect("expected ops");
    assert_eq!(format!("{:?}", row.triggers[0].ops), format!("{want:?}"));
}

#[test]
fn become_monarch_for_target_player_compiles_with_target_reg() {
    let f = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Sorcery"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{"Generic": 2}, {"Color": "White"}],
                "power_toughness": null
            },
            "abilities": [{
                "kind": "Spell",
                "args": {
                    "announcement": {
                        "modes": null,
                        "targets": [{
                            "chooser": null,
                            "constraints": [],
                            "count": {"Exactly": {"kind": "Constant", "args": 1}},
                            "distribute": null,
                            "filter": {"kind": "Any"},
                            "kind": "Player",
                            "players": {"kind": "All"},
                            "slot": 0
                        }]
                    },
                    "body": {"instructions": [{
                        "kind": "Effect",
                        "args": {
                            "result": 4294967295,
                            "operation": {
                                "kind": "Keyword",
                                "args": {
                                    "action": "BecomeMonarch",
                                    "actor": {"kind": "One", "args": {"kind": "Target", "args": {"index": 0, "slot": 0}}}
                                }
                            }
                        }
                    }]}
                }
            }]
        }"#,
    );
    let card = lower::lower(&f).expect("targeted become monarch lowers");
    let row =
        layout::compile(&card, &Subtypes::default()).expect("targeted become monarch compiles");
    let want = assemble_text("DESIGNATE r0, #0, #0\nRET").expect("expected ops");
    assert_eq!(format!("{:?}", row.ops), format!("{want:?}"));
}

#[test]
fn take_the_initiative_compiles_to_the_initiative_designation() {
    let f = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Sorcery"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{"Generic": 2}, {"Color": "White"}],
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
                                "kind": "Keyword",
                                "args": {
                                    "action": "TakeInitiative",
                                    "actor": {"kind": "One", "args": {"kind": "AbilityController"}}
                                }
                            }
                        }
                    }]}
                }
            }]
        }"#,
    );
    let card = lower::lower(&f).expect("take the initiative lowers");
    let row = layout::compile(&card, &Subtypes::default()).expect("it compiles");
    let want = assemble_text("DESIGNATE ctx.controller, #1, #0\nRET").expect("expected ops");
    assert_eq!(format!("{:?}", row.ops), format!("{want:?}"));
}

/// The release's flag of a dungeon only a named venture begins is the row's.
#[test]
fn a_dungeon_face_with_the_by_name_flag_has_a_named_row() {
    use gx_ir::ability::{Ability, TriggerEvent};
    use gx_ir::card::Card;
    use gx_ir::effect::Body;
    use gx_ir::filter::CardType;
    let room = Ability::Triggered {
        event: TriggerEvent::Room {
            name: "Only".into(),
            leads_to: Vec::new(),
        },
        body: Body::default(),
    };
    let mut card = Card {
        types: vec![CardType::Dungeon],
        abilities: vec![room],
        ..Card::default()
    };
    let free = layout::compile(&card, &Subtypes::default()).expect("a dungeon compiles");
    assert_eq!((free.dungeon.len(), free.dungeon_named), (1, false));
    card.abilities.push(Ability::Keyword(gx_ir::keyword::Keyword::VentureOnlyByName));
    let named = layout::compile(&card, &Subtypes::default()).expect("a named dungeon compiles");
    assert_eq!((named.dungeon.len(), named.dungeon_named), (1, true));
}
