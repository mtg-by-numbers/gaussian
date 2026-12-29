//! "You may remove a counter from this" inside a resolving payment (CR 118.3,
//! 122.6, 118.12): the synthetic payment ability's source is the routine's
//! source, so the exact shape of the activation cost (a fixed number of one
//! kind from the source) is one `leg::REMOVE_COUNTERS_SELF` leg; any other
//! remove shape still refuses `engine:pay counters`.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::compile;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Counter, Effect};
use gx_ir::filter::{ObjRef, PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::pay::Pay;
use gx_ir::value::Value;
use gx_prog::spell::leg;

fn payment(from: ObjRef, counter: Option<Counter>, count: Value) -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![
            Effect::Pay(Box::new(Pay {
                cost: Cost {
                    parts: vec![CostPart::RemoveCounters {
                        from: gx_ir::filter::ObjSet::One(from),
                        counter,
                        count,
                    }],
                },
            })),
            Effect::If {
                cond: Cond::Paid(0),
                then: vec![Effect::GainLife(
                    PlayerSet::One(PlayerRef::You),
                    Value::Fixed(1),
                )],
                otherwise: Vec::new(),
            },
        ],
        ..Default::default()
    }
}

#[test]
fn removing_counters_from_the_source_is_its_leg() {
    let b = payment(ObjRef::Source, Some(Counter::Charge), Value::Fixed(2));
    let c = compile(&b, &Subtypes::default()).expect("compiles");
    let kind = u32::from(leg::REMOVE_COUNTERS_SELF);
    assert!(
        c.words
            .iter()
            .any(|w| w & 0xffff == kind && w >> 16 & 0xff == 2),
        "{:?}",
        c.words
    );
}

#[test]
fn other_remove_shapes_still_refuse() {
    let st = Subtypes::default();
    for b in [
        payment(ObjRef::Source, None, Value::Fixed(1)),
        payment(ObjRef::Source, Some(Counter::Charge), Value::Fixed(0)),
        payment(ObjRef::Target(0), Some(Counter::Charge), Value::Fixed(1)),
    ] {
        assert_eq!(compile(&b, &st).unwrap_err(), "engine:pay counters");
    }
}
