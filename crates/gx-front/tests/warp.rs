//! Lowering for Warp (CR 702.185).
//!
//! An `Ability::Mechanic` node for `Warp` with a valid alternative cost and
//! null amount and filter lowers to `[Ability::Casting(AlternativeCost),
//! Ability::Casting(WarpRider)]`; missing cost or non-null amount/filter
//! refuses as `engine:mechanic Warp`.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::index::Index;
use gx_front::lower::mech::kw2::dash;
use gx_front::lower::{self, mech};
use gx_front::ogram::{self, FaceRec, Release};
use gx_ir::ability::Ability;
use gx_ir::casting::Casting;

/// Real 9/9 artifact creature with mana cost {9} and Warp {3} (CR 702.185a).
const WARP_CREATURE: &str = "1bd584d5-4e11-428c-b51e-462e4292b07f";

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

#[test]
fn warp_mechanic_lowers_to_alternative_cost_and_rider() {
    assert!(dash::lowers("Warp"));
    let v = json(
        r#"{"kind":"Mechanic","args":{"mechanic":"Warp","filter":null,"amount":null,"cost":{"parts":[{"Mana":[{"Generic":1},{"Color":"Blue"}]}]}}}"#,
    );
    let abs = dash::abilities(&v)
        .expect("Warp handled by dash::abilities")
        .expect("Warp lowers");
    assert_eq!(abs.len(), 2);
    assert!(matches!(
        &abs[0],
        Ability::Casting(c) if matches!(c.as_ref(), Casting::AlternativeCost(_))
    ));
    assert_eq!(abs[1], Ability::Casting(Box::new(Casting::WarpRider)));
}

#[test]
fn warp_mechanic_with_extra_fields_or_missing_cost_refuses() {
    for sample in [
        r#"{"kind":"Mechanic","args":{"mechanic":"Warp","filter":null,"amount":null,"cost":null}}"#,
        r#"{"kind":"Mechanic","args":{"mechanic":"Warp","filter":null,"amount":{"kind":"Constant","args":1},"cost":{"parts":[{"Mana":[{"Generic":1}]}]}}}"#,
        r#"{"kind":"Mechanic","args":{"mechanic":"Warp","filter":{"kind":"CardType","args":"Creature"},"amount":null,"cost":{"parts":[{"Mana":[{"Generic":1}]}]}}}"#,
    ] {
        let v = json(sample);
        assert_eq!(
            dash::abilities(&v),
            Some(Err("engine:mechanic Warp".to_owned())),
            "sample should refuse: {sample}"
        );
    }
}

#[test]
fn warp_presentation_face_lowers() {
    let warp = r#"{"kind":"WithPresentation","args":{"ability":{"kind":"Mechanic","args":{"mechanic":"Warp","filter":null,"amount":null,"cost":{"parts":[{"Mana":[{"Generic":3}]}]}}},"label":null,"reminder":true}}"#;
    let body = format!(
        r#"{{"characteristics":{{"card_types":["Artifact","Creature"],"supertypes":[],"subtypes":[],"color_indicator":[],"mana_cost":[{{"Generic":9}}],"power_toughness":[9,9]}},"abilities":[{warp}]}}"#
    );
    let rec = FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000003624".into(),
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
    let card = lower::lower(&rec).expect("warp face lowers");
    assert!(
        card.abilities
            .contains(&Ability::Casting(Box::new(Casting::WarpRider)))
    );
    let kinds: std::collections::BTreeSet<String> = ["Mechanic::Warp".to_owned()].into();
    assert_eq!(mech::missing(&kinds).count(), 0);
}

#[test]
fn real_warp_face_lowers() {
    let Some(dir) = ogram::default_dir() else {
        println!("warp: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("pinned release opens");
    let ix = Index::open(&rel).expect("lowered index opens");
    let lowered = ix
        .lower_one(WARP_CREATURE)
        .expect("lower_one succeeds")
        .expect("warp face lowers");
    assert!(
        lowered
            .card
            .abilities
            .contains(&Ability::Casting(Box::new(Casting::WarpRider))),
        "expected Casting::WarpRider in {:?}",
        lowered.card.abilities
    );
}
