//! The object a trigger fired for as a damage source (CR 603.2, 120.3): "when a
//! creature enters, it deals 2 damage to each opponent" compiles to a loop over
//! the one-member event group whose member is the damage op's source, so the
//! entering object, not the trigger's source, deals the damage. Outside a
//! trigger body no event names an object and the instruction refuses.
//!
//! The card is invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::routine::compile;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::effect::{Body, Effect, Recipient};
use gx_ir::filter::{CardType, Filter, ObjRef, PlayerRef, PlayerSet, Zone};
use gx_ir::value::Value;
use gx_prog::op::{Instr, Opcode};
use gx_prog::spell::this;

/// "It deals 2 damage to each opponent."
fn body() -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![Effect::DamageFrom {
            source: ObjRef::EventSubject,
            to: Recipient::Players(PlayerSet::Opponents(PlayerRef::You)),
            amount: Value::Fixed(2),
        }],
        ..Default::default()
    }
}

fn enters() -> Card {
    Card {
        types: vec![CardType::Enchantment],
        abilities: vec![Ability::Triggered {
            event: TriggerEvent::ZoneChange {
                from: None,
                to: Zone::Battlefield,
                objects: Filter::Type(CardType::Creature),
            },
            body: body(),
        }],
        ..Card::default()
    }
}

#[test]
fn the_damage_source_is_the_loop_member_of_the_event_group() {
    let row = layout::compile(&enters(), &Subtypes::default())
        .expect("an event subject damage source in a trigger body compiles");
    let tr = &row.triggers[0];
    assert_ne!(tr.this & this::GROUP, 0, "the routine reads the group");
    let ops: Vec<Instr> = tr
        .ops
        .iter()
        .map(|o| Instr::decode(*o).expect("a compiled op decodes"))
        .collect();
    let each = ops
        .iter()
        .position(|i| i.op == Opcode::ForEachObj)
        .expect("loops over the group");
    let member = ops[each].args[0];
    let deals: Vec<&Instr> = ops.iter().filter(|i| i.op == Opcode::DealDamage).collect();
    assert!(!deals.is_empty(), "{ops:?}");
    for d in deals {
        assert_eq!(d.args[0], member, "the member is the source: {ops:?}");
    }
}

#[test]
fn outside_a_trigger_body_it_refuses() {
    let e = compile(&body(), &Subtypes::default()).err();
    assert_eq!(e.as_deref(), Some("engine:event subject outside a trigger"));
}
