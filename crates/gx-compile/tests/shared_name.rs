//! Compiling `ActCond::SharedName` (CR 602.5b, 201.2) to one
//! `gx_prog::spell::leg::REQUIRES_SAME_NAME` leg in `gx_compile::layout`: the
//! count and the filter; the leg is not `REQUIRES_CONTROL`.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_ir::ability::{Ability, ActCond, Limits};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, PlayerRef, PlayerSet};
use gx_ir::value::Value;
use gx_prog::filter::Filter as ProgFilter;
use gx_prog::spell::leg;

fn card(cond: ActCond) -> Card {
    Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Activated {
            cost: Cost {
                parts: vec![CostPart::Tap],
            },
            limits: Limits {
                cond: Some(cond),
                ..Limits::default()
            },
            body: Body {
                targets: Vec::new(),
                effects: vec![Effect::Draw(
                    PlayerSet::One(PlayerRef::You),
                    Value::Fixed(1),
                )],
                ..Default::default()
            },
        }],
        ..Card::default()
    }
}

/// "Activate only if you control three or more lands with the same name"
/// compiles to one `REQUIRES_SAME_NAME` leg with the count and a filter.
#[test]
fn a_shared_name_condition_compiles_to_one_leg() {
    let cond = ActCond::SharedName {
        n: 3,
        filter: Filter::Type(CardType::Land),
    };
    let row = compile(&card(cond), &Subtypes::default()).expect("compiles");
    let legs = &row.abilities[0].legs;
    assert_eq!(legs.len(), 1, "one leg, the restriction");
    assert_eq!(legs[0].kind, leg::REQUIRES_SAME_NAME);
    assert_ne!(legs[0].kind, leg::REQUIRES_CONTROL);
    assert_eq!(legs[0].n, 3);
    assert_ne!(legs[0].filter, ProgFilter::ANY);
}
