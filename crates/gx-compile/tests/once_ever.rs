//! Compiling "activate only once" (CR 602.5b) into a
//! [`gx_prog::spell_legs::ONCE_EVER`] leg in `gx_compile::layout`.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, PlayerRef, PlayerSet};
use gx_ir::value::Value;
use gx_prog::filter::Filter as ProgFilter;
use gx_prog::spell::Leg;
use gx_prog::spell_legs::ONCE_EVER;

fn card(limits: Limits) -> Card {
    Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Activated {
            cost: Cost {
                parts: vec![CostPart::Mana(ManaCost {
                    generic: 1,
                    ..ManaCost::default()
                })],
            },
            limits,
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

/// CR 602.5b: `once: true` compiles to exactly one `ONCE_EVER` leg.
#[test]
fn once_ability_compiles_with_leg() {
    let row = compile(
        &card(Limits {
            once: true,
            ..Limits::default()
        }),
        &Subtypes::default(),
    )
    .expect("compiles");
    let want = Leg {
        kind: ONCE_EVER,
        n: 1,
        filter: ProgFilter::ANY,
    };
    assert_eq!(row.abilities[0].legs, vec![want]);
}

/// Without `once` no `ONCE_EVER` leg is pushed.
#[test]
fn an_ability_without_once_has_no_leg() {
    let row = compile(&card(Limits::default()), &Subtypes::default()).expect("compiles");
    assert!(row.abilities[0].legs.is_empty());
}
