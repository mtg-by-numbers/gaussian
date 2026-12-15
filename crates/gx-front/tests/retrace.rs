//! Retrace lowers to `Ability::Casting(Casting::Retrace)` while non-null cost,
//! amount or filter stay refused as `engine:mechanic Retrace` (CR 702.81a).

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::index::Index;
use gx_front::lower::{self, mech};
use gx_front::ogram::{self, FaceRec, Release};
use gx_ir::ability::Ability;
use gx_ir::casting::Casting;

/// Four real retrace spells with spell abilities from the pinned release (CR 702.81a).
const REAL_RETRACE: [&str; 4] = [
    "a21c85f3-482b-47e5-9321-0ca21e110bd8",
    "380e9992-b5d2-4fbe-a8c3-c37220846e0a",
    "05eccdee-84f8-42d5-b79c-36d081656915",
    "0f58f791-469a-4a22-996e-4906c0914858",
];

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

#[test]
fn retrace_lowers_and_refuses_parameters() {
    assert!(mech::MECHANICS.contains(&"Retrace"));
    let v = json(
        r#"{"kind":"Mechanic","args":{"mechanic":"Retrace","filter":null,"amount":null,"cost":null}}"#,
    );
    assert_eq!(
        mech::ability(&v),
        Some(Ok(Ability::Casting(Box::new(Casting::Retrace))))
    );
    assert_eq!(
        mech::missing(&["Mechanic::Retrace".to_owned()].into()).count(),
        0
    );

    let want = "engine:mechanic Retrace";
    for bad in [
        r#"{"kind":"Mechanic","args":{"mechanic":"Retrace","filter":null,"amount":null,"cost":{"parts":[{"Mana":[{"Generic":1}]}]}}}"#,
        r#"{"kind":"Mechanic","args":{"mechanic":"Retrace","filter":null,"amount":{"kind":"Constant","args":1},"cost":null}}"#,
        r#"{"kind":"Mechanic","args":{"mechanic":"Retrace","filter":{"kind":"CardType","args":"Land"},"amount":null,"cost":null}}"#,
    ] {
        assert_eq!(mech::ability(&json(bad)), Some(Err(want.to_owned())));
    }
}

#[test]
fn retrace_presentation_face_and_real_faces_lower() {
    let spell = r#"{"kind":"Spell","args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"kind":"Effect","args":{"operation":{"kind":"Draw","args":{"amount":{"kind":"Constant","args":1},"players":{"kind":"One","args":{"kind":"AbilityController"}}}},"result":4294967295}}]}}}"#;
    let retrace = r#"{"kind":"WithPresentation","args":{"ability":{"kind":"Mechanic","args":{"mechanic":"Retrace","filter":null,"amount":null,"cost":null}},"label":null,"reminder":true}}"#;
    let rec = FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000003945".into(),
        name: "Stub Standin".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json(&format!(
            r#"{{"characteristics":{{"card_types":["Sorcery"],"supertypes":[],"subtypes":[],"color_indicator":[],"mana_cost":[{{"Color":"Red"}}],"power_toughness":null}},"abilities":[{spell},{retrace}]}}"#
        )),
    };
    let card = lower::lower(&rec).expect("retrace face lowers");
    assert!(
        card.abilities
            .contains(&Ability::Casting(Box::new(Casting::Retrace)))
    );

    let Some(dir) = ogram::default_dir() else {
        return;
    };
    let rel = Release::open(&dir).expect("pinned release opens");
    let idx = Index::open(&rel).expect("index opens");
    for id in REAL_RETRACE {
        let lowered = idx
            .lower_one(id)
            .expect("oracle lookup ok")
            .unwrap_or_else(|| panic!("real retrace face {id} failed to lower"));
        assert!(
            lowered
                .card
                .abilities
                .contains(&Ability::Casting(Box::new(Casting::Retrace))),
            "{id} missing Casting::Retrace"
        );
    }
}

#[test]
fn jump_start_lowers_and_refuses_parameters() {
    assert!(mech::kw3::MECHANICS.contains(&"JumpStart"));
    let v = json(
        r#"{"kind":"Mechanic","args":{"mechanic":"JumpStart","filter":null,"amount":null,"cost":null}}"#,
    );
    assert_eq!(
        mech::ability(&v),
        Some(Ok(Ability::Casting(Box::new(Casting::JumpStart))))
    );
    let bad = r#"{"kind":"Mechanic","args":{"mechanic":"JumpStart","filter":null,"amount":{"kind":"Constant","args":1},"cost":null}}"#;
    assert_eq!(
        mech::ability(&json(bad)),
        Some(Err("engine:mechanic JumpStart".to_owned()))
    );
}

#[test]
fn escape_lowers_its_cost_and_refuses_parameters() {
    assert!(mech::kw3::MECHANICS.contains(&"Escape"));
    let cost = r#"{"parts":[{"Mana":[{"Generic":2},{"Color":"Red"}]},{"Move":{"destination":{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}},"selections":[{"choose":{"Exactly":{"args":3,"kind":"Constant"}},"objects":{"args":{"filter":{"args":{"args":{"kind":"Source"},"kind":"SameObject"},"kind":"Not"},"kind":"Card","scope":{"Players":{"players":{"args":{"kind":"AbilityController"},"kind":"One"},"zone":"Graveyard"}}},"kind":"Zone"}}]}}]}"#;
    let ok = format!(
        r#"{{"kind":"Mechanic","args":{{"mechanic":"Escape","filter":null,"amount":null,"cost":{cost}}}}}"#
    );
    assert!(matches!(
        mech::ability(&json(&ok)),
        Some(Ok(Ability::Casting(c))) if matches!(*c, Casting::Escape(_))
    ));
    let bare = r#"{"kind":"Mechanic","args":{"mechanic":"Escape","filter":null,"amount":null,"cost":null}}"#;
    assert_eq!(
        mech::ability(&json(bare)),
        Some(Err("engine:mechanic Escape".to_owned()))
    );
}
