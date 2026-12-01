//! Real cards with mana beyond one unit of a fixed type (CR 106.1, 106.4,
//! 106.6, 605.1a), chosen from the pool by their shape, never by name:
//! a `{T}` ability that adds several units of one type its controller chooses
//! compiles to one ability per type, each adding the same count, and the
//! program has flexible mana; a `{T}` ability whose mana has a restriction on
//! how it is spent lowers, compiles to an `ADD_MANA` naming its class word (`routine.rs` resolves
//! `k@F<off>`), and the program has restricted mana. Prints counts only. Skips, saying so,
//! when the release is absent.

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_front::ir::ability::Ability;
use gx_front::ir::cost::CostPart;
use gx_front::ir::effect::Effect;
use gx_front::lower::{self, Lowered};
use gx_front::ogram;
use gx_view::ce::part::Program;

fn pool() -> Option<Vec<Lowered>> {
    let dir = ogram::default_dir()?;
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    Some(lower::cached(&rel).expect("the faces decode"))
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
    let Some(pool) = pool() else {
        println!("real_mana_more: SKIP: {}", ogram::ABSENT);
        return;
    };
    let sources: Vec<(&Lowered, (usize, u8))> = pool
        .iter()
        .filter_map(|l| several_of_one_type(l).map(|s| (l, s)))
        .collect();
    println!(
        "real_mana_more: several-of-one-type sources: {}",
        sources.len()
    );
    let (card, (colours, amount)) = sources
        .iter()
        .find(|(l, _)| gx_compile::layout::compile(&l.card, &Default::default()).is_ok())
        .expect("a source compiles");
    let row = gx_compile::layout::compile(&card.card, &Default::default()).unwrap();
    assert_eq!(row.abilities.len(), *colours, "one ability per type");
    for a in &row.abilities {
        assert!(a.mana && a.tap);
        assert_eq!(a.adds.len(), 1);
        assert_eq!(a.adds.first().map(|x| x.1), Some(*amount), "the same count");
    }
    let book = RealBook::of(&[card]).expect("the program");
    assert!(book.has_flex_mana());
    assert!(!book.has_restricted_mana());
    println!("real_mana_more: abilities={colours} amount={amount}");
}

#[test]
fn restricted_mana_lowers_compiles_and_the_program_has_it() {
    let Some(pool) = pool() else {
        println!("real_mana_more: SKIP: {}", ogram::ABSENT);
        return;
    };
    let some: Vec<&Lowered> = pool.iter().filter(|l| restricted(l)).collect();
    println!(
        "real_mana_more: restricted-mana cards lowered: {}",
        some.len()
    );
    assert!(!some.is_empty());
    let st = gx_compile::filter::Subtypes::default();
    let ok: Vec<&Lowered> = some
        .iter()
        .copied()
        .filter(|l| gx_compile::layout::compile(&l.card, &st).is_ok())
        .collect();
    println!(
        "real_mana_more: restricted-mana cards compiling: {}",
        ok.len()
    );
    let card = ok.first().expect("a restricted source compiles");
    let book = RealBook::of(&[card]).expect("the program");
    assert!(book.has_restricted_mana());
}
