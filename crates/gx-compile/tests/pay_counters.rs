//! "You may remove a counter from this" inside a resolving payment (CR 118.3,
//! 122.6, 118.12): the synthetic payment ability's source is the routine's
//! source, so the exact shape of the activation cost (a fixed number of one
//! kind from the source) is one `leg::REMOVE_COUNTERS_SELF` leg; any other
//! remove shape of it is refused, by the payment or by the table of cost parts.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::routine::compile;
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Counter, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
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
    // CR 122.1: which kind goes is the payer's choice; an activation asks it, this payment does not.
    let any = payment(ObjRef::Source, None, Value::Fixed(1));
    assert_eq!(compile(&any, &st).unwrap_err(), "engine:pay counters");
    let none = payment(ObjRef::Source, Some(Counter::Charge), Value::Fixed(0));
    assert_eq!(compile(&none, &st).unwrap_err(), "compile:counter count");
    let target = payment(ObjRef::Target(0), Some(Counter::Charge), Value::Fixed(1));
    assert_eq!(
        compile(&target, &st).unwrap_err(),
        "engine:cost remove counters"
    );
}

/// What an artifact with an activation of cost `parts` refuses; `None` when it compiles.
fn activation(parts: Vec<CostPart>) -> Option<String> {
    let card = Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Activated {
            cost: Cost { parts },
            limits: Limits::default(),
            body: Body {
                effects: vec![Effect::GainLife(
                    PlayerSet::One(PlayerRef::You),
                    Value::Fixed(1),
                )],
                ..Default::default()
            },
        }],
        ..Card::default()
    };
    layout::compile(&card, &Subtypes::default()).err()
}

/// CR 601.2h: the frame holds two kinds said, so a cost of three counters of no named kind refuses.
#[test]
fn an_activation_asks_for_two_kinds_at_most() {
    let of = |n| CostPart::RemoveCounters {
        from: ObjSet::One(ObjRef::Source),
        counter: None,
        count: Value::Fixed(n),
    };
    assert_eq!(activation(vec![of(2)]), None);
    let no = Some("engine:cost remove counters any kind".to_owned());
    assert_eq!(activation(vec![of(3)]), no);
}

/// CR 601.2h: a part of more than 15 objects counts them in the word that holds the permanent whose counter
/// goes, so no cost has both.
#[test]
fn a_picked_counter_and_a_part_counted_in_the_same_word_refuse() {
    let creature = Filter::Type(CardType::Creature);
    let cost = |n, counter| {
        vec![
            CostPart::RemoveCountersFrom {
                filter: creature.clone(),
                counter,
                count: 1,
            },
            CostPart::Sacrifice {
                set: ObjSet::Zone {
                    zone: Zone::Battlefield,
                    players: None,
                    filter: creature.clone(),
                },
                count: n,
            },
        ]
    };
    assert_eq!(activation(cost(15, None)), None);
    assert_eq!(activation(cost(16, Some(Counter::Charge))), None);
    let no = Some("engine:cost counter pick with a counted part".to_owned());
    assert_eq!(activation(cost(16, None)), no);
}
