//! Compilation of Freerunning (CR 702.173) into a tally-gated alternative
//! cost record (`flag::ALTERNATIVE | flag::AT_LEAST | flag::TALLY`) and its
//! loop fingerprint clamp.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_front::lower::index::Index;
use gx_front::ogram::{self, Release};
use gx_ir::ability::Ability;
use gx_ir::arith::{Expr, History};
use gx_ir::card::Card;
use gx_ir::casting::Casting;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::filter::{CardType, PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value};
use gx_prog::casting::flag;
use gx_prog::spell::tally;

/// Real Assassin creature {4}{B} with Freerunning {3}{B} (CR 702.173a).
const FREERUNNING_CREATURE: &str = "aea65f96-3c76-4761-9a7a-2d5c10d75ca0";
/// Real sorcery {4}{U} with Freerunning {1}{U} drawing three cards (CR 702.173a).
const FREERUNNING_SORCERY: &str = "f96f1b4c-f06a-4374-8d8f-aaa06c6108c3";

fn creature_with(abilities: Vec<Ability>) -> Card {
    Card {
        types: vec![CardType::Creature],
        pt: Some((4, 3)),
        abilities,
        ..Card::default()
    }
}

fn freerunning_cond(n: i32) -> Cond {
    Cond::Compare(
        Value::Expr(Box::new(Expr::TurnHistory(
            PlayerSet::One(PlayerRef::You),
            History::FreerunningDamage,
        ))),
        Cmp::Ge,
        Value::Fixed(n),
    )
}

#[test]
fn freerunning_compiles_to_tally_gated_alternative_cost() {
    let st = Subtypes::default();
    let alt_cost = Cost {
        parts: vec![CostPart::Mana(ManaCost {
            generic: 3,
            pips: [0, 0, 1, 0, 0, 0],
            ..ManaCost::default()
        })],
    };
    let row = compile(
        &creature_with(vec![Ability::Casting(Box::new(Casting::If(
            Box::new(freerunning_cond(1)),
            Box::new(Casting::AlternativeCost(Box::new(alt_cost))),
        )))]),
        &st,
    )
    .expect("freerunning compiles");
    let rec = row
        .casting
        .records
        .iter()
        .find(|r| r.alternative())
        .expect("alternative record");
    assert_eq!(rec.flags, flag::ALTERNATIVE | flag::AT_LEAST | flag::TALLY);
    assert_eq!(rec.subtype, tally::FREERUNNING_DAMAGE);
    assert_eq!(rec.at_least, 1);
    assert_eq!(rec.pips, [0, 0, 1, 0, 0, 0, 0, 3]);
    assert_eq!(
        row.tally_clamp().of(usize::from(tally::FREERUNNING_DAMAGE)),
        2,
        "loop fingerprint must track freerunning tally up to threshold + 1"
    );
}

#[test]
fn freerunning_with_zero_threshold_refuses() {
    let st = Subtypes::default();
    let alt_cost = Cost {
        parts: vec![CostPart::Mana(ManaCost {
            generic: 1,
            ..ManaCost::default()
        })],
    };
    let err = compile(
        &creature_with(vec![Ability::Casting(Box::new(Casting::If(
            Box::new(freerunning_cond(0)),
            Box::new(Casting::AlternativeCost(Box::new(alt_cost))),
        )))]),
        &st,
    )
    .unwrap_err();
    assert_eq!(err, "engine:conditional cast cost condition");
}

#[test]
fn real_freerunning_faces_compile() {
    let Some(dir) = ogram::default_dir() else {
        println!("freerunning: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("pinned release opens");
    let ix = Index::open(&rel).expect("lowered index opens");
    let st = Subtypes::default();
    for (oid, want_pips) in [
        (FREERUNNING_CREATURE, [0, 0, 1, 0, 0, 0, 0, 3]),
        (FREERUNNING_SORCERY, [0, 1, 0, 0, 0, 0, 0, 1]),
    ] {
        let lowered = ix
            .lower_one(oid)
            .expect("lower_one succeeds")
            .unwrap_or_else(|| panic!("freerunning face {oid} lowers"));
        let row = compile(&lowered.card, &st)
            .unwrap_or_else(|e| panic!("freerunning face {oid} compiles: {e}"));
        let rec = row
            .casting
            .records
            .iter()
            .find(|r| r.alternative() && r.tally())
            .expect("tally-gated alternative record");
        assert_eq!(rec.subtype, tally::FREERUNNING_DAMAGE);
        assert_eq!(rec.at_least, 1);
        assert_eq!(rec.pips, want_pips);
    }
}
