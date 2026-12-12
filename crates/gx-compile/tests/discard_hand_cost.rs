//! "Discard your hand" as an activated cost (CR 118.3, 701.9a): one
//! `spell_legs::DISCARD_HAND` the engine pays by discarding the whole hand in
//! one batch. On main it refused `engine:cost part other`.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, PlayerRef, PlayerSet};
use gx_ir::value::Value;
use gx_prog::spell_legs::DISCARD_HAND;

fn with_cost(parts: Vec<CostPart>) -> Card {
    Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Activated {
            cost: Cost { parts },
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
fn a_discard_hand_cost_compiles_to_its_leg() {
    let c = with_cost(vec![CostPart::Tap, CostPart::DiscardHand]);
    let row = compile(&c, &Subtypes::default()).expect("compiles");
    let a = &row.abilities[0];
    assert!(a.tap);
    let legs: Vec<u8> = a.legs.iter().map(|l| l.kind).collect();
    assert_eq!(legs, vec![DISCARD_HAND]);
}
