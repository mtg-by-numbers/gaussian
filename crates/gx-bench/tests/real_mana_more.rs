//! Real cards with mana beyond one unit of a fixed type (CR 106.1, 106.4,
//! 106.6, 605.1a), chosen from the pool by their shape, never by name:
//! a `{T}` ability that adds several units of one type its controller chooses
//! compiles to one ability per type, each adding the same count, and the
//! program has flexible mana; a `{T}` ability whose mana has a restriction on
//! how it is spent lowers, compiles to an `ADD_MANA` naming its class word (`routine.rs` resolves
//! `k@F<off>`), and the program has restricted mana. Prints counts only. Skips, saying so,
//! when the release is absent.

gx_alloc::install!();

mod pinned_cards;

use gx_bench::real::RealBook;
use gx_front::ir::ability::Ability;
use gx_front::ir::cost::CostPart;
use gx_front::ir::effect::Effect;
use gx_front::lower::Lowered;
use gx_front::ogram;
use gx_view::ce::part::Program;

fn pool(ids: &[&str]) -> Option<Vec<Lowered>> {
    let dir = ogram::default_dir()?;
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    Some(pinned_cards::lower_ids(&rel, ids))
}

/// The count of a `{T}` ability that adds that many units of a type chosen
/// among several, if the card has one as its only ability.
fn several_of_one_type(l: &Lowered) -> Option<(usize, u8)> {
    match l.card.abilities.as_slice() {
        [Ability::Activated { cost, body, .. }] if cost.parts == [CostPart::Tap] => {
            match body.effects.as_slice() {
                [
                    Effect::AddManaChoice {
                        colours,
                        amount,
                        identity: false,
                    },
                ] if *amount >= 2 => Some((colours.len(), *amount)),
                _ => None,
            }
        }
        _ => None,
    }
}

fn restricted(l: &Lowered) -> bool {
    l.card.abilities.iter().any(|a| {
        matches!(a, Ability::Activated { body, .. }
            if body.effects.iter().any(|e| matches!(e, Effect::AddManaMore(_))))
    })
}

#[test]
fn a_real_source_of_several_mana_of_one_type_is_one_ability_per_type() {
    let Some(pool) = pool(&[CARD]) else {
        println!("real_mana_more: SKIP: {}", ogram::ABSENT);
        return;
    };
    const CARD: &str = "9a02a9a7-39d9-4763-85d3-747a0540b60b";
    let card = pool
        .iter()
        .find(|l| l.oracle_id == CARD)
        .expect("pinned source lowers");
    let (colours, amount) = several_of_one_type(card).expect("pinned source shape");
    let row = gx_compile::layout::compile(&card.card, &Default::default())
        .expect("pinned source compiles");
    assert_eq!(row.abilities.len(), colours, "one ability per type");
    for a in &row.abilities {
        assert!(a.mana && a.tap);
        assert_eq!(a.adds.len(), 1);
        assert_eq!(a.adds.first().map(|x| x.1), Some(amount), "the same count");
    }
    let book = RealBook::of(&[card]).expect("the program");
    assert!(book.features().flex_mana);
    assert!(!book.has_restricted_mana());
    println!("real_mana_more: abilities={colours} amount={amount}");
}

#[test]
fn restricted_mana_lowers_compiles_and_the_program_has_it() {
    let Some(pool) = pool(&[CARD]) else {
        println!("real_mana_more: SKIP: {}", ogram::ABSENT);
        return;
    };
    const CARD: &str = "1d07856b-d9ef-418c-bd06-3888dbcaddf4";
    let st = gx_compile::filter::Subtypes::default();
    let card = pool
        .iter()
        .find(|l| l.oracle_id == CARD)
        .expect("pinned restricted source lowers");
    assert!(
        restricted(card) && gx_compile::layout::compile(&card.card, &st).is_ok(),
        "pinned restricted source compiles"
    );
    let book = RealBook::of(&[card]).expect("the program");
    assert!(book.has_restricted_mana());
}
