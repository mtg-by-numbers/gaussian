//! Lowering for Freerunning (CR 702.173).
//!
//! An `Ability::Mechanic` node for `Freerunning` with a valid alternative cost
//! and null amount and filter lowers to a tally-gated `Casting::If` alternative
//! cost reading the caster's `History::FreerunningDamage` tally; missing cost
//! or non-null amount/filter refuses as `engine:mechanic Freerunning`.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::index::Index;
use gx_front::lower::{self, mech};
use gx_front::ogram::{self, FaceRec, Release};
use gx_ir::ability::Ability;
use gx_ir::arith::{Expr, History};
use gx_ir::casting::Casting;
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value as Num};

/// Real Assassin creature {4}{B} with Freerunning {3}{B} (CR 702.173a).
const FREERUNNING_CREATURE: &str = "aea65f96-3c76-4761-9a7a-2d5c10d75ca0";
/// Real sorcery {4}{U} with Freerunning {1}{U} drawing three cards (CR 702.173a).
const FREERUNNING_SORCERY: &str = "f96f1b4c-f06a-4374-8d8f-aaa06c6108c3";
/// Real Assassin creature {2}{B} with Freerunning {1}{B} and ETB draw/lose life.
const FREERUNNING_ETB: &str = "10e0ccdf-9a31-402a-9fbf-f501ce63fa52";

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn is_freerunning_gate(a: &Ability) -> bool {
    let Ability::Casting(c) = a else {
        return false;
    };
    let Casting::If(cond, inner) = c.as_ref() else {
        return false;
    };
    matches!(
        cond.as_ref(),
        Cond::Compare(
            Num::Expr(e),
            Cmp::Ge,
            Num::Fixed(1),
        ) if matches!(
            e.as_ref(),
            Expr::TurnHistory(PlayerSet::One(PlayerRef::You), History::FreerunningDamage)
        )
    ) && matches!(inner.as_ref(), Casting::AlternativeCost(_))
}

#[test]
fn freerunning_presentation_face_lowers() {
    let node = r#"{"kind":"WithPresentation","args":{"ability":{"kind":"Mechanic","args":{"mechanic":"Freerunning","filter":null,"amount":null,"cost":{"parts":[{"Mana":[{"Generic":3},{"Color":"Black"}]}]}}},"label":null,"reminder":true}}"#;
    let body = format!(
        r#"{{"characteristics":{{"card_types":["Creature"],"supertypes":[],"subtypes":["Assassin"],"color_indicator":[],"mana_cost":[{{"Generic":4}},{{"Color":"Black"}}],"power_toughness":[4,3]}},"abilities":[{node}]}}"#
    );
    let rec = FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000003629".into(),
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
    let card = lower::lower(&rec).expect("freerunning face lowers");
    assert!(card.abilities.iter().any(is_freerunning_gate));
    let kinds: std::collections::BTreeSet<String> = ["Mechanic::Freerunning".to_owned()].into();
    assert_eq!(mech::missing(&kinds).count(), 0);
}

#[test]
fn freerunning_with_extra_fields_or_missing_cost_refuses() {
    for sample in [
        r#"{"kind":"Mechanic","args":{"mechanic":"Freerunning","filter":null,"amount":null,"cost":null}}"#,
        r#"{"kind":"Mechanic","args":{"mechanic":"Freerunning","filter":null,"amount":{"kind":"Constant","args":1},"cost":{"parts":[{"Mana":[{"Generic":1}]}]}}}"#,
        r#"{"kind":"Mechanic","args":{"mechanic":"Freerunning","filter":{"kind":"CardType","args":"Creature"},"amount":null,"cost":{"parts":[{"Mana":[{"Generic":1}]}]}}}"#,
    ] {
        let v = json(sample);
        assert_eq!(
            mech::ability(&v),
            Some(Err("engine:mechanic Freerunning".to_owned())),
            "sample should refuse: {sample}"
        );
    }
}

#[test]
fn real_freerunning_faces_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("freerunning: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("pinned release opens");
    let ix = Index::open(&rel).expect("lowered index opens");
    for oid in [FREERUNNING_CREATURE, FREERUNNING_SORCERY, FREERUNNING_ETB] {
        let lowered = ix
            .lower_one(oid)
            .expect("lower_one succeeds")
            .unwrap_or_else(|| panic!("freerunning face {oid} lowers"));
        assert!(
            lowered.card.abilities.iter().any(is_freerunning_gate),
            "expected gated alternative cost in {:?}",
            lowered.card.abilities
        );
    }
}
