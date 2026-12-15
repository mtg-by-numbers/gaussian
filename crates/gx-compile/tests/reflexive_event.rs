//! A reflexive trigger whose body reads the first trigger's event object
//! ("when you do, put a +1/+1 counter on that creature"; CR 603.12, 603.2).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::TriggerEvent;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, Counter, Effect};
use gx_ir::filter::{Filter, ObjSet};
use gx_ir::pay::Pay;
use gx_ir::value::Value;

/// "You may pay {3}. When you do, put a +1/+1 counter on that creature."
fn body() -> Body {
    let pay = Effect::PayMust(Box::new(Pay {
        cost: Cost {
            parts: vec![CostPart::Mana(ManaCost {
                generic: 3,
                ..ManaCost::default()
            })],
        },
    }));
    let counter = Effect::AddCounters {
        on: ObjSet::EventGroup,
        counter: Counter::PlusOne,
        count: Value::Fixed(1),
    };
    Body {
        effects: vec![
            Effect::May(vec![
                pay,
                Effect::Reflexive {
                    after: 0,
                    body: Box::new(Body {
                        effects: vec![counter],
                        ..Default::default()
                    }),
                },
            ]),
        ],
        ..Default::default()
    }
}

#[test]
fn a_reflexive_body_reading_the_attacker_compiles() {
    let st = Subtypes::default();
    let ev = TriggerEvent::Attacks(Filter::Any);
    let row = layout::trigger_row(&ev, &body(), &st).expect("the reflexive read compiles");
    assert_eq!(row.on, gx_prog::spell::On::Attacks);
    // The row keeps the group the reflexive trigger takes its creature from.
    assert_ne!(row.this & gx_prog::spell::this::GROUP, 0);
    assert_eq!(row.this & gx_prog::spell::this::BATCH, 0);
}

/// A batch of attackers has many creatures, not one: the carried group is the
/// one object of a single event, so a batch trigger refuses.
#[test]
fn a_batch_trigger_does_not_carry_its_group_to_a_reflexive_trigger() {
    let st = Subtypes::default();
    let ev = TriggerEvent::Batch(Box::new(TriggerEvent::Attacks(Filter::Any)));
    let err = layout::trigger_row(&ev, &body(), &st).expect_err("refused");
    assert_eq!(err, "engine:event group without a batch of objects");
}

/// An event that names no object has no group to carry.
#[test]
fn an_event_without_an_object_does_not_carry_one() {
    let st = Subtypes::default();
    let ev = TriggerEvent::Step {
        step: gx_ir::ability::Step::End,
        players: gx_ir::filter::PlayerSet::One(gx_ir::filter::PlayerRef::You),
    };
    assert!(layout::trigger_row(&ev, &body(), &st).is_err());
}
