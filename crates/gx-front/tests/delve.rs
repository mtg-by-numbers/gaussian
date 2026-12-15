//! Delve lowers to `Ability::Casting(Casting::Delve)` while non-null cost,
//! amount or filter stay refused as `engine:mechanic Delve` (CR 702.66a).

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower;
use gx_front::lower::mech;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::casting::Casting;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn delve_face() -> FaceRec {
    let v = json(
        r#"{
            "characteristics": {
                "card_types": ["Creature"],
                "supertypes": [],
                "subtypes": ["Zombie"],
                "mana_cost": [{"Generic": 6}, {"Color": "Black"}],
                "power_toughness": [5, 5]
            },
            "abilities": [
                {"kind":"Mechanic","args":{"mechanic":"Delve","filter":null,"amount":null,"cost":null}}
            ]
        }"#,
    );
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
fn delve_lowers() {
    assert!(mech::MECHANICS.contains(&"Delve"));
    let v = json(
        r#"{"kind":"Mechanic","args":{"mechanic":"Delve","filter":null,"amount":null,"cost":null}}"#,
    );
    assert_eq!(
        mech::ability(&v),
        Some(Ok(Ability::Casting(Box::new(Casting::Delve))))
    );
}

#[test]
fn delve_face_lowers() {
    let card = lower::lower(&delve_face()).expect("delve face lowers");
    assert!(
        card.abilities
            .contains(&Ability::Casting(Box::new(Casting::Delve)))
    );
}

#[test]
fn delve_with_parameters_stays_refused() {
    let want = "engine:mechanic Delve";
    let with_cost = json(
        r#"{"kind":"Mechanic","args":{"mechanic":"Delve","filter":null,"amount":null,"cost":{"parts":[{"Mana":[{"Generic":1}]}]}}}"#,
    );
    assert_eq!(mech::ability(&with_cost), Some(Err(want.to_owned())));

    let with_amount = json(
        r#"{"kind":"Mechanic","args":{"mechanic":"Delve","filter":null,"amount":{"kind":"Constant","args":1},"cost":null}}"#,
    );
    assert_eq!(mech::ability(&with_amount), Some(Err(want.to_owned())));

    let with_filter = json(
        r#"{"kind":"Mechanic","args":{"mechanic":"Delve","filter":{"kind":"CardType","args":"Artifact"},"amount":null,"cost":null}}"#,
    );
    assert_eq!(mech::ability(&with_filter), Some(Err(want.to_owned())));
}
