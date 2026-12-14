//! Lowering for Spectacle (CR 702.137).
//!
//! An `Ability::Mechanic` node for `Spectacle` with a valid alternative cost
//! and null amount and filter lowers to
//! `Ability::Casting(Casting::If(Cond::OpponentHistory(History::LifeLost, Cmp::Ge, 1), AlternativeCost(cost)))`;
//! missing cost or non-null amount/filter refuses as `engine:mechanic Spectacle`.
//! A source test for `ObjectState::CostPaid("Spectacle")` lowers to `Cond::AltCostPaid`.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::index::Index;
use gx_front::lower::{self, ability, flow, mech};
use gx_front::ogram::{self, FaceRec, Release};
use gx_ir::ability::Ability;
use gx_ir::arith::History;
use gx_ir::casting::Casting;
use gx_ir::effect::Effect;
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value as Num};

/// Real sorcery {2}{R} with Spectacle {R} dealing 3 damage (CR 702.137a).
const SPECTACLE_SORCERY: &str = "c43b616e-ef87-4c12-810b-a1a3260168fa";
/// Real 4/2 creature {2}{B}{R} with Spectacle {3}{B}{R} and an enters trigger
/// testing "if its spectacle cost was paid" (CR 702.137a).
const SPECTACLE_INTERVENING: &str = "2e7a03ac-44bb-45f1-b209-85fc3b6e90d3";
/// Real 2/2 creature {1}{R} with Spectacle {2}{B}{R} and an `If` body testing
/// "if its spectacle cost was paid" (CR 702.137a).
const SPECTACLE_IF_BODY: &str = "bad5b8d4-9089-4ebd-8eaa-07552737c527";

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

#[test]
fn spectacle_mechanic_lowers_to_conditional_alternative_cost() {
    let v = json(
        r#"{"kind":"Mechanic","args":{"mechanic":"Spectacle","filter":null,"amount":null,"cost":{"parts":[{"Mana":[{"Color":"Red"}]}]}}}"#,
    );
    let ab = mech::ability(&v)
        .expect("Spectacle handled by mech::ability")
        .expect("Spectacle lowers");
    let Ability::Casting(c) = ab else {
        panic!("expected Ability::Casting, got {ab:?}");
    };
    let Casting::If(cond, inner) = *c else {
        panic!("expected Casting::If, got {c:?}");
    };
    assert_eq!(
        *cond,
        Cond::OpponentHistory(History::LifeLost, Cmp::Ge, Num::Fixed(1))
    );
    assert!(matches!(*inner, Casting::AlternativeCost(_)));
}

#[test]
fn spectacle_mechanic_with_extra_fields_or_missing_cost_refuses() {
    for sample in [
        r#"{"kind":"Mechanic","args":{"mechanic":"Spectacle","filter":null,"amount":null,"cost":null}}"#,
        r#"{"kind":"Mechanic","args":{"mechanic":"Spectacle","filter":null,"amount":{"kind":"Constant","args":1},"cost":{"parts":[{"Mana":[{"Color":"Red"}]}]}}}"#,
        r#"{"kind":"Mechanic","args":{"mechanic":"Spectacle","filter":{"kind":"CardType","args":"Creature"},"amount":null,"cost":{"parts":[{"Mana":[{"Color":"Red"}]}]}}}"#,
    ] {
        let v = json(sample);
        assert_eq!(
            mech::ability(&v),
            Some(Err("engine:mechanic Spectacle".to_owned())),
            "sample should refuse: {sample}"
        );
    }
}

#[test]
fn spectacle_cost_paid_condition_lowers_to_alt_cost_paid() {
    assert!(flow::KINDS.contains(&"ObjectState::CostPaid"));
    assert!(flow::KINDS.contains(&"CastCost::Spectacle"));
    let paid = json(
        r#"{"kind":"ObjectMatches","args":{"object":{"kind":"Source"},"filter":{"kind":"State","args":{"CostPaid":"Spectacle"}}}}"#,
    );
    assert_eq!(flow::condition(&paid), Ok(Cond::AltCostPaid));
    let not_paid = json(
        r#"{"kind":"ObjectMatches","args":{"object":{"kind":"Source"},"filter":{"kind":"Not","args":{"kind":"State","args":{"CostPaid":"Spectacle"}}}}}"#,
    );
    assert_eq!(
        flow::condition(&not_paid),
        Ok(Cond::Not(Box::new(Cond::AltCostPaid)))
    );
    // Another cast cost keeps refusing.
    let other = json(
        r#"{"kind":"ObjectMatches","args":{"object":{"kind":"Source"},"filter":{"kind":"State","args":{"CostPaid":"Prowl"}}}}"#,
    );
    assert!(flow::condition(&other).is_err());
    let _ = ability::ability;
}

#[test]
fn spectacle_presentation_face_lowers() {
    let spec = r#"{"kind":"WithPresentation","args":{"ability":{"kind":"Mechanic","args":{"mechanic":"Spectacle","filter":null,"amount":null,"cost":{"parts":[{"Mana":[{"Generic":2},{"Color":"Red"}]}]}}},"label":null,"reminder":true}}"#;
    let body = format!(
        r#"{{"characteristics":{{"card_types":["Creature"],"supertypes":[],"subtypes":[],"color_indicator":[],"mana_cost":[{{"Generic":3}},{{"Color":"Red"}}],"power_toughness":[5,2]}},"abilities":[{spec}]}}"#
    );
    let rec = FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000003632".into(),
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
    let card = lower::lower(&rec).expect("spectacle face lowers");
    assert!(card.abilities.iter().any(|a| matches!(
        a,
        Ability::Casting(c) if matches!(
            c.as_ref(),
            Casting::If(cond, inner)
                if matches!(cond.as_ref(), Cond::OpponentHistory(History::LifeLost, Cmp::Ge, Num::Fixed(1)))
                && matches!(inner.as_ref(), Casting::AlternativeCost(_))
        )
    )));
    let kinds: std::collections::BTreeSet<String> = ["Mechanic::Spectacle".to_owned()].into();
    assert_eq!(mech::missing(&kinds).count(), 0);
}

#[test]
fn real_spectacle_faces_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("spectacle: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("pinned release opens");
    let ix = Index::open(&rel).expect("lowered index opens");

    for oid in [SPECTACLE_SORCERY, SPECTACLE_INTERVENING, SPECTACLE_IF_BODY] {
        let lowered = ix
            .lower_one(oid)
            .expect("lower_one succeeds")
            .unwrap_or_else(|| panic!("spectacle face {oid} refused"));
        assert!(
            lowered
                .card
                .abilities
                .iter()
                .any(|a| matches!(a, Ability::Casting(c) if matches!(c.as_ref(), Casting::If(..)))),
            "expected conditional alternative cost on {oid}: {:?}",
            lowered.card.abilities
        );
    }

    let intervening = ix
        .lower_one(SPECTACLE_INTERVENING)
        .expect("lower_one succeeds")
        .expect("spectacle intervening face lowers");
    assert!(intervening.card.abilities.iter().any(|a| matches!(
        a,
        Ability::Triggered { body, .. }
            if matches!(body.effects.first(), Some(Effect::Intervening(Cond::AltCostPaid)))
    )));

    let if_body = ix
        .lower_one(SPECTACLE_IF_BODY)
        .expect("lower_one succeeds")
        .expect("spectacle if-body face lowers");
    assert!(if_body.card.abilities.iter().any(|a| matches!(
        a,
        Ability::Triggered { body, .. }
            if matches!(body.effects.first(), Some(Effect::If { cond: Cond::AltCostPaid, .. }))
    )));
}
