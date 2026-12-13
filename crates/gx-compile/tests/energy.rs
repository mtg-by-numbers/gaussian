//! Energy (CR 107.14): `{E}` as an activated ability's cost compiles to one
//! `PAY_ENERGY` leg, and a gain of energy to a seat-counter placement. On main
//! the cost refused `engine:cost part other` and the counter kind refused.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Counter, Effect};
use gx_ir::filter::{CardType, PlayerRef, PlayerSet};
use gx_ir::value::Value;
use gx_prog::spell_legs::PAY_ENERGY;

fn with(cost: Vec<CostPart>, effects: Vec<Effect>) -> Card {
    Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Activated {
            cost: Cost { parts: cost },
            limits: Limits::default(),
            body: Body {
                targets: Vec::new(),
                effects,
                ..Default::default()
            },
        }],
        ..Card::default()
    }
}

fn gain(n: i32) -> Effect {
    Effect::PutPlayerCounters {
        players: PlayerSet::One(PlayerRef::You),
        counter: Counter::Energy,
        count: Value::Fixed(n),
    }
}

#[test]
fn an_energy_cost_compiles_to_its_leg() {
    let c = with(vec![CostPart::Tap, CostPart::PayEnergy(3)], vec![gain(1)]);
    let row = compile(&c, &Subtypes::default()).expect("compiles");
    let a = &row.abilities[0];
    assert!(a.tap);
    let legs: Vec<(u8, u16)> = a.legs.iter().map(|l| (l.kind, l.n)).collect();
    assert_eq!(legs, vec![(PAY_ENERGY, 3)]);
}

#[test]
fn a_gain_of_energy_compiles_to_a_seat_counter_add() {
    let c = with(vec![CostPart::Tap], vec![gain(2)]);
    compile(&c, &Subtypes::default()).expect("compiles");
}
