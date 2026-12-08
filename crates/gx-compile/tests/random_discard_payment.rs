//! "Discard a card at random" in a resolving payment (CR 701.9b, 118.3): the
//! activation's `DISCARD_RANDOM` leg in the payment's cost entry; a filtered
//! random discard carries its filter. Hand-built IR only.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::pay::Pay;
use gx_ir::value::Value;
use gx_prog::spell::leg;

fn paid(filter: Filter) -> Result<Vec<u32>, String> {
    let body = Body {
        targets: Vec::new(),
        effects: vec![
            Effect::Pay(Box::new(Pay {
                cost: Cost {
                    parts: vec![CostPart::Discard {
                        count: 2,
                        filter,
                        random: true,
                    }],
                },
            })),
            Effect::If {
                cond: Cond::Paid(0),
                then: vec![Effect::Draw(
                    PlayerSet::One(PlayerRef::You),
                    Value::Fixed(1),
                )],
                otherwise: Vec::new(),
            },
        ],
        ..Default::default()
    };
    routine::compile(&body, &Subtypes::default()).map(|c| c.words)
}

/// CR 701.9b: the payment's entry holds one `DISCARD_RANDOM` leg of two.
#[test]
fn a_random_discard_is_a_payment_leg() {
    let w = paid(Filter::Any).expect("compiles");
    assert_eq!(w.first(), Some(&1), "{w:?}");
    assert_eq!(
        w.get(3),
        Some(&(u32::from(leg::DISCARD_RANDOM) | 2 << 16)),
        "{w:?}"
    );
}

/// CR 701.9b: a filtered random discard is the same leg with the filter's
/// words, picked among the hand's passing cards by the engine.
#[test]
fn a_filtered_random_discard_is_a_payment_leg() {
    let any = paid(Filter::Any).expect("compiles");
    let w = paid(Filter::Type(CardType::Creature)).expect("compiles");
    assert_eq!(w.get(3), any.get(3), "{w:?}");
    assert_ne!(w, any, "the filter's words ride in the entry: {w:?}");
}
