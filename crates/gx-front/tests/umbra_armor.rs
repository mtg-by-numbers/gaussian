//! Lowering for Umbra armor (CR 702.89).
//!
//! An `Ability::Mechanic` node for `UmbraArmor` with null cost, amount and
//! filter lowers to `Ability::Replacement(Repl::UmbraArmor)`; anything else
//! refuses as `engine:mechanic UmbraArmor`.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::index::Index;
use gx_front::lower::{self, mech};
use gx_front::ogram::{self, FaceRec, Release};
use gx_ir::ability::{Ability, Repl};

/// Real Aura with enchant creature, +1/+1 & first strike, and umbra armor (CR 702.89a).
const UMBRA_AURA_W: &str = "354affb3-1be7-4a9e-91da-2989eb54f62d";

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

#[test]
fn umbra_armor_mechanic_lowers_to_replacement() {
    assert!(mech::MECHANICS.contains(&"UmbraArmor"));
    let v = json(
        r#"{"kind":"Mechanic","args":{"mechanic":"UmbraArmor","filter":null,"amount":null,"cost":null}}"#,
    );
    assert_eq!(
        mech::ability(&v),
        Some(Ok(Ability::Replacement(Repl::UmbraArmor)))
    );
}

#[test]
fn umbra_armor_mechanic_with_extra_fields_refuses() {
    for sample in [
        r#"{"kind":"Mechanic","args":{"mechanic":"UmbraArmor","filter":null,"amount":{"kind":"Constant","args":1},"cost":null}}"#,
        r#"{"kind":"Mechanic","args":{"mechanic":"UmbraArmor","filter":{"kind":"CardType","args":"Creature"},"amount":null,"cost":null}}"#,
        r#"{"kind":"Mechanic","args":{"mechanic":"UmbraArmor","filter":null,"amount":null,"cost":{"parts":[{"Mana":[{"Generic":1}]}]}}}"#,
    ] {
        let v = json(sample);
        assert_eq!(
            mech::ability(&v),
            Some(Err("engine:mechanic UmbraArmor".to_owned())),
            "sample should refuse: {sample}"
        );
    }
}

#[test]
fn umbra_armor_presentation_lowers() {
    let ua = r#"{"kind":"WithPresentation","args":{"ability":{"kind":"Mechanic","args":{"mechanic":"UmbraArmor","filter":null,"amount":null,"cost":null}},"label":null,"reminder":true}}"#;
    let body = format!(
        r#"{{"characteristics":{{"card_types":["Enchantment"],"supertypes":[],"subtypes":["Aura"],"color_indicator":[],"mana_cost":[{{"Color":"White"}}],"power_toughness":null}},"abilities":[{{"kind":"Enchant","args":{{"hosts":{{"Permanents":{{"kind":"CardType","args":"Creature"}}}}}}}},{ua}]}}"#
    );
    let rec = FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000003626".into(),
        name: "Stub Mantle".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Absent".into(),
        meld: None,
        card: json(&body),
    };
    let card = lower::lower(&rec).expect("umbra armor face lowers");
    assert!(
        card.abilities
            .contains(&Ability::Replacement(Repl::UmbraArmor))
    );
}

#[test]
fn real_umbra_armor_face_lowers() {
    let Some(dir) = ogram::default_dir() else {
        println!("umbra_armor: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("pinned release opens");
    let ix = Index::open(&rel).expect("lowered index opens");
    let lowered = ix
        .lower_one(UMBRA_AURA_W)
        .expect("lower_one succeeds")
        .expect("umbra armor face lowers");
    assert!(
        lowered
            .card
            .abilities
            .contains(&Ability::Replacement(Repl::UmbraArmor)),
        "expected Repl::UmbraArmor in {:?}",
        lowered.card.abilities
    );
}
