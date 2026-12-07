//! The lowered reduction compiles: an `Ability::Activated` whose cost carries
//! `CostPart::ReduceGenericEach { per: 1, filter }` (built by
//! `gx_front::lower::lanes::m1_t2`) compiles to one
//! `gx_prog::spell::leg::REDUCE_EACH` leg with `n` 1 in `gx_compile::layout`.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, PlayerRef, PlayerSet};
use gx_ir::value::Value;
use gx_prog::spell::leg;

fn body() -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![Effect::GainLife(
            PlayerSet::One(PlayerRef::You),
            Value::Fixed(1),
        )],
        ..Default::default()
    }
}

/// CR 601.2f, 118.7: the part the front lowers compiles to one leg, after the
/// mana and `{T}` parts.
#[test]
fn the_lowered_reduction_compiles_to_one_leg() {
    let card = Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Activated {
            cost: Cost {
                parts: vec![
                    CostPart::Mana(ManaCost {
                        pips: [0, 1, 0, 0, 0, 0],
                        generic: 5,
                        ..ManaCost::default()
                    }),
                    CostPart::Tap,
                    CostPart::ReduceGenericEach {
                        per: 1,
                        filter: Filter::AllOf(vec![
                            Filter::Type(CardType::Artifact),
                            Filter::Not(Box::new(Filter::SameObject(ObjRef::Source))),
                        ]),
                    },
                ],
            },
            limits: Limits::default(),
            body: body(),
        }],
        ..Card::default()
    };
    let row = compile(&card, &Subtypes::default()).expect("compiles");
    let ab = &row.abilities[0];
    assert_eq!(ab.legs.len(), 1);
    assert_eq!(ab.legs[0].kind, leg::REDUCE_EACH);
    assert_eq!(ab.legs[0].n, 1);
    assert_eq!(ab.cost[gx_prog::spell::GENERIC], 5);
}
