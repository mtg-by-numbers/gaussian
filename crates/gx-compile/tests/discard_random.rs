//! "Discard a card at random" as an activated cost (CR 701.9b, 602.2b): one
//! `leg::DISCARD_RANDOM` the engine pays with random picks over the hand.
//! On main it refused `engine:cost discard at random`.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, PlayerRef, PlayerSet};
use gx_ir::value::Value;
use gx_prog::spell::leg;

fn with_discard(filter: Filter) -> Card {
    Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Activated {
            cost: Cost {
                parts: vec![CostPart::Discard {
                    count: 2,
                    filter,
                    random: true,
                }],
            },
            limits: Limits::default(),
            body: Body {
                targets: Vec::new(),
                effects: vec![Effect::GainLife(
                    PlayerSet::One(PlayerRef::You),
                    Value::Fixed(1),
                )],
                ..Default::default()
            },
        }],
        ..Card::default()
    }
}

#[test]
fn a_random_discard_compiles_to_its_leg() {
    let row = compile(&with_discard(Filter::Any), &Subtypes::default()).expect("compiles");
    let legs: Vec<(u8, u16)> = row.abilities[0]
        .legs
        .iter()
        .map(|l| (l.kind, l.n))
        .collect();
    assert_eq!(legs, vec![(leg::DISCARD_RANDOM, 2)]);
}

/// CR 701.9b: a random discard of only some cards is the same leg with the
/// filter, so the engine picks among the passing cards.
#[test]
fn a_filtered_random_discard_compiles_with_its_filter() {
    let c = with_discard(Filter::Type(CardType::Creature));
    let row = compile(&c, &Subtypes::default()).expect("compiles");
    let l = row.abilities[0].legs[0];
    assert_eq!((l.kind, l.n), (leg::DISCARD_RANDOM, 2));
    assert_ne!(l.filter, gx_prog::filter::Filter::ANY);
}
