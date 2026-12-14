//! Lowering for Ninjutsu (CR 702.49).

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::index::Index;
use gx_front::lower::{self, mech};
use gx_front::ogram::{self, FaceRec, Release};
use gx_ir::ability::Ability;
use gx_ir::scoped::ScopeZone;

/// Real 5/5 creature with mana cost {4}{B}{B} and Ninjutsu {3}{B} (CR 702.49a).
const NINJUTSU_CREATURE: &str = "1e79b7bf-8a2d-4585-81d0-755dce78a4ea";

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

#[test]
fn ninjutsu_lowers_to_hand_scoped_ability_and_refuses_malformed() {
    assert!(mech::MECHANICS.contains(&"Ninjutsu"));
    let v = json(
        r#"{"kind":"Mechanic","args":{"mechanic":"Ninjutsu","filter":null,"amount":null,"cost":{"parts":[{"Mana":[{"Generic":1},{"Color":"Blue"}]}]}}}"#,
    );
    let ab = mech::ability(&v)
        .expect("Ninjutsu handled")
        .expect("Ninjutsu lowers");
    assert!(matches!(
        ab,
        Ability::Scoped(s) if s.zone == ScopeZone::Hand && !s.cycling && matches!(s.ability, Ability::Activated { .. })
    ));
    for bad in [
        r#"{"kind":"Mechanic","args":{"mechanic":"Ninjutsu","filter":null,"amount":null,"cost":null}}"#,
        r#"{"kind":"Mechanic","args":{"mechanic":"Ninjutsu","filter":null,"amount":{"kind":"Constant","args":1},"cost":{"parts":[{"Mana":[{"Generic":1}]}]}}}"#,
        r#"{"kind":"Mechanic","args":{"mechanic":"Ninjutsu","filter":{"kind":"CardType","args":"Creature"},"amount":null,"cost":{"parts":[{"Mana":[{"Generic":1}]}]}}}"#,
    ] {
        assert_eq!(
            mech::ability(&json(bad)),
            Some(Err("engine:mechanic Ninjutsu".to_owned()))
        );
    }
}

#[test]
fn ninjutsu_presentation_face_and_real_face_lower() {
    let is_hand =
        |a: &Ability| matches!(a, Ability::Scoped(s) if s.zone == ScopeZone::Hand && !s.cycling);
    let ninj = r#"{"kind":"WithPresentation","args":{"ability":{"kind":"Mechanic","args":{"mechanic":"Ninjutsu","filter":null,"amount":null,"cost":{"parts":[{"Mana":[{"Generic":3},{"Color":"Black"}]}]}}},"label":null,"reminder":true}}"#;
    let body = format!(
        r#"{{"characteristics":{{"card_types":["Creature"],"supertypes":[],"subtypes":["Ninja"],"color_indicator":[],"mana_cost":[{{"Generic":4}},{{"Color":"Black"}},{{"Color":"Black"}}],"power_toughness":[5,5]}},"abilities":[{ninj}]}}"#
    );
    let rec = FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000003625".into(),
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
    assert!(
        lower::lower(&rec)
            .expect("ninjutsu face lowers")
            .abilities
            .iter()
            .any(is_hand)
    );
    assert_eq!(
        mech::missing(&["Mechanic::Ninjutsu".to_owned()].into()).count(),
        0
    );

    let Some(dir) = ogram::default_dir() else {
        return;
    };
    let rel = Release::open(&dir).expect("pinned release opens");
    let lowered = Index::open(&rel)
        .expect("index")
        .lower_one(NINJUTSU_CREATURE)
        .expect("ok")
        .expect("lowers");
    assert!(lowered.card.abilities.iter().any(is_hand));
}

#[test]
fn commander_ninjutsu_lowers_to_a_hand_or_command_scoped_ability() {
    assert!(mech::MECHANICS.contains(&"CommanderNinjutsu"));
    let v = json(
        r#"{"kind":"Mechanic","args":{"mechanic":"CommanderNinjutsu","filter":null,"amount":null,"cost":{"parts":[{"Mana":[{"Color":"Blue"},{"Color":"Black"}]}]}}}"#,
    );
    let ab = mech::ability(&v)
        .expect("handled")
        .expect("CommanderNinjutsu lowers");
    assert!(matches!(
        ab,
        Ability::Scoped(s) if s.zone == ScopeZone::HandOrCommand && matches!(s.ability, Ability::Activated { .. })
    ));
    let bad = r#"{"kind":"Mechanic","args":{"mechanic":"CommanderNinjutsu","filter":null,"amount":null,"cost":null}}"#;
    assert_eq!(
        mech::ability(&json(bad)),
        Some(Err("engine:mechanic CommanderNinjutsu".to_owned()))
    );
}
