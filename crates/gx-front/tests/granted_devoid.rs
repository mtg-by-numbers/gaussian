//! A granted devoid refuses at lowering (`engine:granted devoid`): granted
//! characteristic-defining abilities are not built (CR 702.114a, 604.3).

gx_alloc::install!();

use gx_front::json;
use gx_front::lower;
use gx_front::lower::effects;
use gx_front::ogram::FaceRec;

fn face(grant: &str) -> FaceRec {
    let card = format!(
        r#"{{"characteristics":{{"card_types":["Enchantment"],"supertypes":[],"subtypes":["Aura"],"mana_cost":[{{"Color":"Green"}}]}},
        "abilities":[{{"kind":"Static","args":{{"kind":"Ordinary",
            "affected":{{"Objects":{{"kind":"One","args":{{"kind":"Source"}}}}}},
            "changes":[{{"kind":"GrantKeyword","args":{grant}}}]}}}}]}}"#
    );
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json::parse(card.as_bytes()).expect("card json"),
    }
}

fn effect_args(grant: &str) -> json::Value {
    let t = format!(
        r#"{{"duration":"EndOfTurn","evaluation":"Snapshot","source":{{"kind":"Source"}},
        "affected":{{"Objects":{{"kind":"One","args":{{"kind":"Source"}}}}}},
        "changes":[{{"kind":"GrantKeyword","args":{grant}}}]}}"#
    );
    json::parse(t.as_bytes()).expect("effect json")
}

#[test]
fn a_static_that_grants_devoid_refuses() {
    let e = lower::lower(&face(r#"{"kind":"Devoid"}"#)).unwrap_err();
    assert!(e.contains("engine:granted devoid"), "{e}");
}

#[test]
fn a_static_that_grants_flying_still_lowers() {
    lower::lower(&face(r#"{"kind":"Flying"}"#)).expect("lowers");
}

#[test]
fn an_effect_that_grants_devoid_refuses() {
    let e = effects::effect(&effect_args(r#"{"kind":"Devoid"}"#)).unwrap_err();
    assert!(e.contains("engine:granted devoid"), "{e}");
}

#[test]
fn an_effect_that_grants_flying_still_lowers() {
    effects::effect(&effect_args(r#"{"kind":"Flying"}"#)).expect("lowers");
}
