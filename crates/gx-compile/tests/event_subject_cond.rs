//! `Cond::EventSubjectIs` (CR 603.2, 608.2h): "if that land is a Plains" in a
//! landfall trigger's body tests the event's object through the event group
//! (`FOR_EACH_OBJ` over it, `TEST`, `MAX`), so a live object reads as it is
//! and a departed one from its held copy. Outside a trigger body no event
//! names an object and the condition refuses.
//!
//! The card is invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::routine::compile;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, PlayerRef, PlayerSet, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::Value;
use gx_prog::op::{Instr, Opcode};
use gx_prog::spell::this;

/// "If that land is a land, you gain 2 life, otherwise 1."
fn body() -> Body {
    let gain = |n| Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Fixed(n));
    Body {
        targets: Vec::new(),
        effects: vec![Effect::If {
            cond: Cond::EventSubjectIs(Filter::Type(CardType::Land)),
            then: vec![gain(2)],
            otherwise: vec![gain(1)],
        }],
        ..Default::default()
    }
}

fn landfall() -> Card {
    Card {
        types: vec![CardType::Enchantment],
        abilities: vec![Ability::Triggered {
            event: TriggerEvent::ZoneChange {
                from: None,
                to: Zone::Battlefield,
                objects: Filter::Type(CardType::Land),
            },
            body: body(),
        }],
        ..Card::default()
    }
}

#[test]
fn a_trigger_tests_the_event_object_through_the_event_group() {
    let row = layout::compile(&landfall(), &Subtypes::default())
        .expect("an event subject test in a trigger body compiles");
    let tr = &row.triggers[0];
    assert_ne!(tr.this & this::GROUP, 0, "the routine reads the group");
    assert_eq!(tr.this & this::BATCH, 0, "no batch of objects");
    let ops: Vec<Opcode> = tr
        .ops
        .iter()
        .map(|o| Instr::decode(*o).expect("a compiled op decodes").op)
        .collect();
    let at = |op| ops.iter().position(|o| *o == op);
    let (each, test, max) = (
        at(Opcode::ForEachObj).expect("loops over the group"),
        at(Opcode::Test).expect("tests the member"),
        at(Opcode::Max).expect("keeps the best result"),
    );
    assert!(each < test && test < max, "{ops:?}");
}

#[test]
fn outside_a_trigger_body_it_refuses() {
    let e = compile(&body(), &Subtypes::default()).err();
    assert_eq!(e.as_deref(), Some("engine:event subject outside a trigger"));
}
