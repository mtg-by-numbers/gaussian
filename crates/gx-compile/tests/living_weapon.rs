//! `Mechanic::LivingWeapon` lowering and compilation (CR 702.92a):
//! expands Living weapon into an enters-the-battlefield trigger that creates a
//! 0/0 black Phyrexian Germ creature token and attaches the Equipment to it.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::routine::assemble_text;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::filter::{Filter, ObjRef, Zone};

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
fn living_weapon_lowers_and_compiles() {
    let f = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Artifact"],
                "supertypes": [],
                "subtypes": ["Equipment"],
                "mana_cost": [{"Generic": 2}],
                "power_toughness": null
            },
            "abilities": [{
                "kind": "WithPresentation",
                "args": {
                    "label": null,
                    "reminder": true,
                    "ability": {
                        "kind": "Mechanic",
                        "args": {
                            "mechanic": "LivingWeapon",
                            "amount": null,
                            "cost": null,
                            "filter": null
                        }
                    }
                }
            }]
        }"#,
    );
    let card = lower::lower(&f).expect("living weapon lowers");
    assert_eq!(card.abilities.len(), 1);
    let Ability::Triggered { event, body } = &card.abilities[0] else {
        panic!("expected triggered ability");
    };
    assert_eq!(
        *event,
        TriggerEvent::ZoneChange {
            from: None,
            to: Zone::Battlefield,
            objects: Filter::SameObject(ObjRef::Source),
        }
    );
    assert_eq!(body.effects.len(), 1);

    let row = layout::compile(&card, &Subtypes::default()).expect("living weapon compiles");
    assert_eq!(row.triggers.len(), 1);
    assert_eq!(row.tokens.triggers.len(), 1);
    assert_eq!(row.tokens.triggers[0].len(), 1);
    let tok = &row.tokens.triggers[0][0];
    assert_eq!(tok.name, "Phyrexian Germ Token");
    assert_eq!(tok.row.power, 0);
    assert_eq!(tok.row.toughness, 0);
    // Black (bit 2).
    assert_eq!(tok.row.colours, 1 << 2);
    let want = assemble_text("CREATE_TOKEN r0, #0, ctx.controller\nATTACH_TO ctx.self, r0\nRET")
        .expect("expected ops assemble");
    assert_eq!(format!("{:?}", row.triggers[0].ops), format!("{want:?}"));
}

#[test]
fn living_weapon_with_arguments_refuses() {
    let f = face_rec(
        r#"{
            "characteristics": {
                "card_types": ["Artifact"],
                "supertypes": [],
                "subtypes": ["Equipment"],
                "mana_cost": [{"Generic": 2}],
                "power_toughness": null
            },
            "abilities": [{
                "kind": "Mechanic",
                "args": {
                    "mechanic": "LivingWeapon",
                    "amount": {"kind": "Constant", "args": 1},
                    "cost": null,
                    "filter": null
                }
            }]
        }"#,
    );
    assert_eq!(
        lower::lower(&f).unwrap_err(),
        "engine:mechanic LivingWeapon"
    );
}
