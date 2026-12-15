//! Lowering for Phasing (CR 702.26).
//!
//! An `Ability::Mechanic` node for `Phasing` with null cost, amount and filter
//! lowers to `Ability::Keyword(Keyword::Phasing)`; anything else refuses as
//! `engine:mechanic Phasing`. Multiple instances on a face deduplicate as
//! redundant (CR 702.26p).

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::{self, mech};
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::keyword::Keyword;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

#[test]
fn phasing_mechanic_lowers_to_keyword() {
    assert!(mech::MECHANICS.contains(&"Phasing"));
    let v = json(
        r#"{"kind":"Mechanic","args":{"mechanic":"Phasing","filter":null,"amount":null,"cost":null}}"#,
    );
    assert_eq!(
        mech::ability(&v),
        Some(Ok(Ability::Keyword(Keyword::Phasing)))
    );
}

#[test]
fn phasing_mechanic_with_extra_fields_refuses() {
    for sample in [
        r#"{"kind":"Mechanic","args":{"mechanic":"Phasing","filter":null,"amount":{"kind":"Constant","args":1},"cost":null}}"#,
        r#"{"kind":"Mechanic","args":{"mechanic":"Phasing","filter":{"kind":"CardType","args":"Creature"},"amount":null,"cost":null}}"#,
        r#"{"kind":"Mechanic","args":{"mechanic":"Phasing","filter":null,"amount":null,"cost":{"parts":[{"Mana":[{"Generic":1}]}]}}}"#,
    ] {
        let v = json(sample);
        assert_eq!(
            mech::ability(&v),
            Some(Err("engine:mechanic Phasing".to_owned())),
            "sample should refuse: {sample}"
        );
    }
}

#[test]
fn phasing_keyword_node_and_presentation_lower_and_dedup() {
    assert_eq!(Keyword::of("Phasing"), Some(Keyword::Phasing));
    let ph = r#"{"kind":"WithPresentation","args":{"ability":{"kind":"Mechanic","args":{"mechanic":"Phasing","filter":null,"amount":null,"cost":null}},"label":null,"reminder":true}}"#;
    let body = format!(
        r#"{{"characteristics":{{"card_types":["Creature"],"supertypes":[],"subtypes":[],"color_indicator":[],"mana_cost":[{{"Generic":3}},{{"Color":"Blue"}}],"power_toughness":[4,4]}},"abilities":[{ph},{ph}]}}"#
    );
    let rec = FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000003023".into(),
        name: "Stub Standin".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json(&body),
    };
    let card = lower::lower(&rec).expect("phasing face lowers");
    assert_eq!(card.abilities, vec![Ability::Keyword(Keyword::Phasing)]);
}
