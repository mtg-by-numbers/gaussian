//! `Mechanic::Afterlife` lowering and compilation (CR 702.135a, 702.135b):
//! expands Afterlife N into a dies trigger that creates N 1/1 white and black
//! Spirit creature tokens with flying.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, keyword_bit};
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::effect::Effect;
use gx_ir::filter::{CardType, Colour, Filter, ObjRef, PlayerRef, Zone};
use gx_ir::keyword::Keyword;
use gx_ir::value::Value as Num;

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
fn afterlife_constant_lowers_and_compiles() {
    let f = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Creature"],
                "supertypes": [],
                "subtypes": ["Human", "Cleric"],
                "mana_cost": [{"Generic": 1}, {"Color": "White"}, {"Color": "Black"}],
                "power_toughness": [2, 1]
            },
            "abilities": [{
                "kind": "WithPresentation",
                "args": {
                    "label": null,
                    "reminder": true,
                    "ability": {
                        "kind": "Mechanic",
                        "args": {
                            "mechanic": "Afterlife",
                            "amount": {"kind": "Constant", "args": 2},
                            "cost": null,
                            "filter": null
                        }
                    }
                }
            }]
        }"#,
    );
    let card = lower::lower(&f).expect("afterlife lowers");
    assert_eq!(card.abilities.len(), 1);
    let Ability::Triggered { event, body } = &card.abilities[0] else {
        panic!("expected triggered ability");
    };
    assert_eq!(
        *event,
        TriggerEvent::ZoneChange {
            from: Some(Zone::Battlefield),
            to: Zone::Graveyard,
            objects: Filter::SameObject(ObjRef::Source),
        }
    );
    assert_eq!(body.effects.len(), 1);
    let Effect::CreateTokens(ct) = &body.effects[0] else {
        panic!("expected CreateTokens");
    };
    assert_eq!(ct.count, Num::Fixed(2));
    assert_eq!(ct.who, PlayerRef::You);
    assert_eq!(ct.face.types, vec![CardType::Creature]);
    assert_eq!(ct.face.subtypes, vec!["Spirit"]);
    assert_eq!(ct.face.colours, vec![Colour::W, Colour::B]);
    assert_eq!(ct.face.pt, Some((1, 1)));
    assert_eq!(ct.face.abilities, vec![Ability::Keyword(Keyword::Flying)]);

    let row = layout::compile(&card, &Subtypes::default()).expect("afterlife compiles");
    assert_eq!(row.triggers.len(), 1);
    assert_eq!(row.tokens.triggers.len(), 1);
    assert_eq!(row.tokens.triggers[0].len(), 1);
    let tok = &row.tokens.triggers[0][0];
    assert_eq!(tok.name, "Spirit Token");
    assert_eq!(tok.row.power, 1);
    assert_eq!(tok.row.toughness, 1);
    assert_ne!(tok.row.keywords & keyword_bit(Keyword::Flying), 0);
    // White (bit 0) + Black (bit 2) + multicoloured (bit 6).
    assert_eq!(tok.row.colours, (1 << 0) | (1 << 2) | (1 << 6));
}

#[test]
fn multiple_afterlife_instances_each_trigger_separately() {
    let f = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Creature"],
                "supertypes": [],
                "subtypes": ["Thrull"],
                "mana_cost": [{"Generic": 2}, {"Color": "White"}, {"Color": "Black"}],
                "power_toughness": [2, 2]
            },
            "abilities": [
                {
                    "kind": "Mechanic",
                    "args": {
                        "mechanic": "Afterlife",
                        "amount": {"kind": "Constant", "args": 1},
                        "cost": null,
                        "filter": null
                    }
                },
                {
                    "kind": "Mechanic",
                    "args": {
                        "mechanic": "Afterlife",
                        "amount": {"kind": "Constant", "args": 1},
                        "cost": null,
                        "filter": null
                    }
                }
            ]
        }"#,
    );
    let card = lower::lower(&f).expect("double afterlife lowers");
    assert_eq!(card.abilities.len(), 2);
    let row = layout::compile(&card, &Subtypes::default()).expect("double afterlife compiles");
    assert_eq!(row.triggers.len(), 2);
}

#[test]
fn non_constant_afterlife_refuses() {
    let f = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Creature"],
                "supertypes": [],
                "subtypes": ["Spirit"],
                "mana_cost": [{"Color": "White"}],
                "power_toughness": [1, 1]
            },
            "abilities": [{
                "kind": "Mechanic",
                "args": {
                    "mechanic": "Afterlife",
                    "amount": {"kind": "AnnouncedX"},
                    "cost": null,
                    "filter": null
                }
            }]
        }"#,
    );
    assert_eq!(lower::lower(&f).unwrap_err(), "engine:mechanic Afterlife");
}
