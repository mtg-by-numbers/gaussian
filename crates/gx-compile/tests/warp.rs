//! Compilation of Warp (CR 702.185) into `rider::WARP` and its alternative
//! cost record.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_front::lower::index::Index;
use gx_front::ogram::{self, Release};
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::casting::Casting;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::filter::CardType;
use gx_prog::casting::rider;

/// Real 9/9 artifact creature with mana cost {9} and Warp {3} (CR 702.185a).
const WARP_CREATURE: &str = "1bd584d5-4e11-428c-b51e-462e4292b07f";

fn creature_with(abilities: Vec<Ability>) -> Card {
    Card {
        types: vec![CardType::Creature],
        pt: Some((3, 3)),
        abilities,
        ..Card::default()
    }
}

#[test]
fn warp_compiles_to_alt_cost_and_warp_rider() {
    let st = Subtypes::default();
    let warp_cost = Cost {
        parts: vec![CostPart::Mana(ManaCost {
            generic: 3,
            ..ManaCost::default()
        })],
    };
    let row = compile(
        &creature_with(vec![
            Ability::Casting(Box::new(Casting::AlternativeCost(Box::new(warp_cost)))),
            Ability::Casting(Box::new(Casting::WarpRider)),
        ]),
        &st,
    )
    .expect("warp creature compiles");
    assert_eq!(row.casting.rider, rider::WARP);
    assert!(row.casting.records.iter().any(|r| r.alternative()));
}

#[test]
fn warp_rider_without_alternative_cost_refuses() {
    let st = Subtypes::default();
    let err = compile(
        &creature_with(vec![Ability::Casting(Box::new(Casting::WarpRider))]),
        &st,
    )
    .unwrap_err();
    assert_eq!(err, "engine:alt rider");
}

#[test]
fn real_warp_face_compiles_with_warp_rider() {
    let Some(dir) = ogram::default_dir() else {
        println!("warp: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("pinned release opens");
    let ix = Index::open(&rel).expect("lowered index opens");
    let st = Subtypes::default();
    let lowered = ix
        .lower_one(WARP_CREATURE)
        .expect("lower_one succeeds")
        .expect("warp face lowers");
    let row = compile(&lowered.card, &st).expect("warp face compiles");
    assert_eq!(row.casting.rider, rider::WARP);
    assert!(row.casting.records.iter().any(|r| r.alternative()));
}
