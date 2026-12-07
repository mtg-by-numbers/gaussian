//! A trigger's event subject lowered as a set (CR 603.2, 608.2c) compiles:
//! "when an object enters under your control, put one +1/+1 counter on that
//! object" is a single-event trigger whose body puts the counter on the
//! one-member event group, so it carries `this::GROUP` and no `BATCH`. The
//! same body on a spell reads a group outside a batch trigger and is refused
//! (`engine:event group outside batch trigger`).
//!
//! The card is invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::effect::{Body, Counter, Effect};
use gx_ir::filter::{CardType, Filter, ObjSet, Relation, Zone};
use gx_ir::value::Value;
use gx_prog::filter::Filter as ProgFilter;
use gx_prog::spell::{On, this};

/// "An object enters under your control."
fn enters_under_your_control() -> TriggerEvent {
    TriggerEvent::ZoneChange {
        from: None,
        to: Zone::Battlefield,
        objects: Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Controller(Relation::You),
        ]),
    }
}

/// "Put one +1/+1 counter on that object."
fn one_counter_on_the_subject() -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![Effect::AddCounters {
            on: ObjSet::EventGroup,
            counter: Counter::PlusOne,
            count: Value::Fixed(1),
        }],
        ..Default::default()
    }
}

fn card_with(abilities: Vec<Ability>) -> Card {
    Card {
        types: vec![CardType::Enchantment],
        abilities,
        ..Card::default()
    }
}

#[test]
fn the_counter_trigger_compiles_with_the_group_and_no_batch() {
    let card = card_with(vec![Ability::Triggered {
        event: enters_under_your_control(),
        body: one_counter_on_the_subject(),
    }]);
    let row = layout::compile(&card, &Subtypes::default()).expect("the trigger compiles");
    assert_eq!(row.triggers.len(), 1);
    let tr = &row.triggers[0];
    assert_eq!(tr.on, On::Enter);
    assert!(!tr.batch, "one occurrence per entering object");
    assert_ne!(
        tr.this & this::GROUP,
        0,
        "the routine reads the event group"
    );
    assert_eq!(tr.this & this::BATCH, 0, "no batch of objects");
    let decoded = ProgFilter::decode(&tr.words).expect("event-group filter in words");
    assert!(decoded.is_event_group());
}

#[test]
fn the_same_body_on_a_spell_is_refused() {
    let card = card_with(vec![Ability::Spell(one_counter_on_the_subject())]);
    let err = layout::compile(&card, &Subtypes::default()).expect_err("a spell reads no group");
    assert_eq!(err, "engine:event group outside batch trigger");
}
