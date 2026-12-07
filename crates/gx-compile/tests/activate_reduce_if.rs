//! Compiling "this ability costs {2} less to activate if an opponent controls
//! three or more artifacts" (CR 601.2f, 118.7): the
//! `gx_ir::cost::CostPart::ReduceGenericIf` part becomes one
//! `gx_prog::spell::leg::REDUCE_IF` leg whose `n` holds the amount in its low
//! byte and the opponent's count in its high byte, and the ability's mana part
//! stays whole (the engine reduces it).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, PlayerRef, PlayerSet};
use gx_ir::value::Value;
use gx_prog::filter::Filter as ProgFilter;
use gx_prog::spell::leg;

fn card(amount: u8, k: u8) -> Card {
    Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Activated {
            cost: Cost {
                parts: vec![
                    CostPart::Mana(ManaCost {
                        generic: 5,
                        ..ManaCost::default()
                    }),
                    CostPart::Tap,
                    CostPart::ReduceGenericIf {
                        amount,
                        opponent_controls: (k, Filter::Type(CardType::Artifact)),
                    },
                ],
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

/// CR 601.2f, 118.7: the part compiles to one `REDUCE_IF` leg, amount 2 in
/// the low byte, count 3 in the high byte, with the counted filter compiled.
#[test]
fn a_reduce_if_part_compiles_to_one_reduce_if_leg() {
    let row = compile(&card(2, 3), &Subtypes::default()).expect("compiles");
    let ab = &row.abilities[0];
    assert_eq!(ab.legs.len(), 1, "one leg, the reduction");
    assert_eq!(ab.legs[0].kind, leg::REDUCE_IF);
    assert_eq!(ab.legs[0].n, 2 | 3 << 8);
    assert_ne!(ab.legs[0].filter, ProgFilter::ANY, "the filter compiles");
    assert_eq!(ab.cost[gx_prog::spell::GENERIC], 5);
}

/// A zero amount or a zero count is no reduction a card prints: it refuses.
#[test]
fn a_reduce_if_with_no_amount_or_count_refuses() {
    for (amount, k) in [(0, 3), (2, 0)] {
        let got = compile(&card(amount, k), &Subtypes::default()).err();
        assert_eq!(got.as_deref(), Some("compile:reduce if count"));
    }
}
