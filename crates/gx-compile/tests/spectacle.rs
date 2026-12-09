//! Compilation of Spectacle (CR 702.137) into a tally-gated alternative cost
//! record (`flag::ALTERNATIVE | flag::AT_LEAST | flag::TALLY`) and its loop
//! fingerprint clamp.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_front::lower::index::Index;
use gx_front::ogram::{self, Release};
use gx_ir::ability::Ability;
use gx_ir::arith::History;
use gx_ir::card::Card;
use gx_ir::casting::Casting;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::filter::CardType;
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value};
use gx_prog::casting::flag;
use gx_prog::spell::{cond, tally};

/// Real sorcery {2}{R} with Spectacle {R} dealing 3 damage (CR 702.137a).
const SPECTACLE_SORCERY: &str = "c43b616e-ef87-4c12-810b-a1a3260168fa";
/// Real 4/2 creature {2}{B}{R} with Spectacle {3}{B}{R} and an enters trigger
/// testing "if its spectacle cost was paid" (CR 702.137a).
const SPECTACLE_INTERVENING: &str = "2e7a03ac-44bb-45f1-b209-85fc3b6e90d3";

fn creature_with(abilities: Vec<Ability>) -> Card {
    Card {
        types: vec![CardType::Creature],
        pt: Some((5, 2)),
        abilities,
        ..Card::default()
    }
}

#[test]
fn spectacle_compiles_to_tally_gated_alternative_cost() {
    let st = Subtypes::default();
    let alt_cost = Cost {
        parts: vec![CostPart::Mana(ManaCost {
            generic: 2,
            pips: [0, 0, 0, 1, 0, 0],
            ..ManaCost::default()
        })],
    };
    let row = compile(
        &creature_with(vec![Ability::Casting(Box::new(Casting::If(
            Box::new(Cond::OpponentHistory(
                History::LifeLost,
                Cmp::Ge,
                Value::Fixed(1),
            )),
            Box::new(Casting::AlternativeCost(Box::new(alt_cost))),
        )))]),
        &st,
    )
    .expect("spectacle creature compiles");
    let rec = row
        .casting
        .records
        .iter()
        .find(|r| r.alternative())
        .expect("alternative record");
    assert_eq!(rec.flags, flag::ALTERNATIVE | flag::AT_LEAST | flag::TALLY);
    assert!(rec.at_least() && rec.tally() && !rec.counted() && !rec.reduces());
    assert_eq!(rec.subtype, tally::LIFE_LOST | tally::ANY_OPPONENT);
    assert_eq!(rec.at_least, 1);
    assert_eq!(rec.pips, [0, 0, 0, 1, 0, 0, 0, 2]);
    assert!(
        row.tally_clamp().of(usize::from(tally::LIFE_LOST)) >= 2,
        "loop fingerprint must keep LIFE_LOST up to at_least + 1"
    );
}

#[test]
fn real_spectacle_faces_compile() {
    let Some(dir) = ogram::default_dir() else {
        println!("spectacle: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("pinned release opens");
    let ix = Index::open(&rel).expect("lowered index opens");
    let st = Subtypes::default();

    let sorcery = ix
        .lower_one(SPECTACLE_SORCERY)
        .expect("lower_one succeeds")
        .expect("spectacle sorcery lowers");
    let row = compile(&sorcery.card, &st).expect("spectacle sorcery compiles");
    let rec = row
        .casting
        .records
        .iter()
        .find(|r| r.alternative())
        .expect("alternative record");
    assert_eq!(rec.flags, flag::ALTERNATIVE | flag::AT_LEAST | flag::TALLY);
    assert_eq!(rec.subtype, tally::LIFE_LOST | tally::ANY_OPPONENT);
    assert_eq!(rec.at_least, 1);
    assert_eq!(rec.pips, [0, 0, 0, 1, 0, 0, 0, 0]);

    let creature = ix
        .lower_one(SPECTACLE_INTERVENING)
        .expect("lower_one succeeds")
        .expect("spectacle creature lowers");
    let row = compile(&creature.card, &st).expect("spectacle creature compiles");
    assert!(
        row.casting
            .records
            .iter()
            .any(|r| r.alternative() && r.tally())
    );
    assert!(row.triggers.iter().any(|t| t.cond.kind == cond::ALT_PAID));
}
