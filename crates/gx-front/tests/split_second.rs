//! Lowering for Split second (CR 702.61).
//!
//! An `Ability::Mechanic` node for `SplitSecond` with null cost, amount and
//! filter lowers to `Ability::Keyword(Keyword::SplitSecond)`; anything else
//! refuses as `engine:mechanic SplitSecond`. Multiple instances on a face
//! deduplicate as redundant (CR 702.61c).

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::index::Index;
use gx_front::lower::{self, mech};
use gx_front::ogram::{self, FaceRec, Release};
use gx_ir::ability::Ability;
use gx_ir::keyword::Keyword;

/// Real instant with split second: destroy target artifact or enchantment (CR 702.61a).
const SPLIT_SECOND_INSTANT: &str = "3e39224c-72ce-4ecc-aa17-12c071ea1f3e";

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

#[test]
fn split_second_mechanic_lowers_to_keyword() {
    assert!(mech::MECHANICS.contains(&"SplitSecond"));
    let v = json(
        r#"{"kind":"Mechanic","args":{"mechanic":"SplitSecond","filter":null,"amount":null,"cost":null}}"#,
    );
    assert_eq!(
        mech::ability(&v),
        Some(Ok(Ability::Keyword(Keyword::SplitSecond)))
    );
}

#[test]
fn split_second_mechanic_with_extra_fields_refuses() {
    for sample in [
        r#"{"kind":"Mechanic","args":{"mechanic":"SplitSecond","filter":null,"amount":{"kind":"Constant","args":1},"cost":null}}"#,
        r#"{"kind":"Mechanic","args":{"mechanic":"SplitSecond","filter":{"kind":"CardType","args":"Creature"},"amount":null,"cost":null}}"#,
        r#"{"kind":"Mechanic","args":{"mechanic":"SplitSecond","filter":null,"amount":null,"cost":{"parts":[{"Mana":[{"Generic":1}]}]}}}"#,
    ] {
        let v = json(sample);
        assert_eq!(
            mech::ability(&v),
            Some(Err("engine:mechanic SplitSecond".to_owned())),
            "sample should refuse: {sample}"
        );
    }
}

#[test]
fn split_second_presentation_lowers_and_dedups() {
    let ss = r#"{"kind":"WithPresentation","args":{"ability":{"kind":"Mechanic","args":{"mechanic":"SplitSecond","filter":null,"amount":null,"cost":null}},"label":null,"reminder":true}}"#;
    let body = format!(
        r#"{{"characteristics":{{"card_types":["Creature"],"supertypes":[],"subtypes":[],"color_indicator":[],"mana_cost":[{{"Generic":2}},{{"Color":"Green"}}],"power_toughness":[2,2]}},"abilities":[{ss},{ss}]}}"#
    );
    let rec = FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000003633".into(),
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
    let card = lower::lower(&rec).expect("split second face lowers");
    assert_eq!(card.abilities, vec![Ability::Keyword(Keyword::SplitSecond)]);
}

#[test]
fn real_split_second_face_lowers() {
    let Some(dir) = ogram::default_dir() else {
        println!("split_second: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("pinned release opens");
    let ix = Index::open(&rel).expect("lowered index opens");
    let lowered = ix
        .lower_one(SPLIT_SECOND_INSTANT)
        .expect("lower_one succeeds")
        .expect("split second face lowers");
    assert!(
        lowered
            .card
            .abilities
            .contains(&Ability::Keyword(Keyword::SplitSecond)),
        "expected Keyword::SplitSecond in {:?}",
        lowered.card.abilities
    );
}
