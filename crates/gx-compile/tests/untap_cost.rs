//! `{Q}` as an activated cost (CR 107.6, 602.2b, 302.6): one
//! `spell_legs::UNTAP_SELF` the engine pays by untapping the source. On main it
//! refused `engine:cost untap`.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, PlayerRef, PlayerSet};
use gx_ir::value::Value;
use gx_prog::spell_legs::UNTAP_SELF;

fn with_cost(parts: Vec<CostPart>) -> Card {
    Card {
        types: vec![CardType::Creature],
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
fn an_untap_cost_compiles_to_its_leg() {
    let row = compile(&with_cost(vec![CostPart::Untap]), &Subtypes::default()).expect("compiles");
    let a = &row.abilities[0];
    assert!(!a.tap);
    let legs: Vec<u8> = a.legs.iter().map(|l| l.kind).collect();
    assert_eq!(legs, vec![UNTAP_SELF]);
}

/// `{T}` and `{Q}` in one cost are not built: it refuses by name.
#[test]
fn tap_and_untap_together_refuse() {
    let c = with_cost(vec![CostPart::Tap, CostPart::Untap]);
    assert_eq!(
        compile(&c, &Subtypes::default()).unwrap_err(),
        "engine:cost untap with tap"
    );
}
