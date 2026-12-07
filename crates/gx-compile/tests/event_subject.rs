//! A trigger that is not a batch reads its event group of one member: an
//! invented IR trigger on a zone change — a creature enters, a creature
//! dies — compiles with the `GROUP` this-bit and without `BATCH`
//! (CR 603.2, 603.10), while an event that carries no object is still
//! refused (`engine:event group without a batch of objects`).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::{Ability, Step, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::value::Value;
use gx_prog::filter::Filter as ProgFilter;
use gx_prog::spell::{On, this};

fn card_with(abilities: Vec<Ability>) -> Card {
    Card {
        types: vec![CardType::Enchantment],
        abilities,
        ..Card::default()
    }
}

/// One triggered ability on `event` whose effect counts the event group.
fn counts_the_group(event: TriggerEvent) -> Card {
    card_with(vec![Ability::Triggered {
        event,
        body: Body {
            targets: Vec::new(),
            effects: vec![Effect::GainLife(
                PlayerSet::One(PlayerRef::You),
                Value::Count(Box::new(ObjSet::EventGroup)),
            )],
            ..Default::default()
        },
    }])
}

fn enters_creature() -> TriggerEvent {
    TriggerEvent::ZoneChange {
        from: None,
        to: Zone::Battlefield,
        objects: Filter::Type(CardType::Creature),
    }
}

#[test]
fn a_single_enters_trigger_reads_its_one_member_group() {
    let row = layout::compile(&counts_the_group(enters_creature()), &Subtypes::default())
        .expect("a single-event group read compiles");
    assert_eq!(row.triggers.len(), 1);
    let tr = &row.triggers[0];
    assert_eq!(tr.on, On::Enter);
    assert!(
        !tr.batch,
        "no batch word: one occurrence per entering object"
    );
    assert_ne!(tr.this & this::GROUP, 0, "the routine reads the group");
    assert_eq!(tr.this & this::BATCH, 0, "no batch of objects");
    let decoded = ProgFilter::decode(&tr.words).expect("event-group filter in words");
    assert!(decoded.is_event_group());
}

#[test]
fn a_single_dies_trigger_reads_its_one_member_group() {
    let event = TriggerEvent::ZoneChange {
        from: Some(Zone::Battlefield),
        to: Zone::Graveyard,
        objects: Filter::Type(CardType::Creature),
    };
    let row = layout::compile(&counts_the_group(event), &Subtypes::default())
        .expect("a single-event dies group read compiles");
    let tr = &row.triggers[0];
    assert_eq!(tr.on, On::Die);
    assert!(!tr.batch);
    assert_ne!(tr.this & this::GROUP, 0);
    assert_eq!(tr.this & this::BATCH, 0);
}

/// Limitation, not a rule (`gx_compile::routine::carries_group`): a step
/// trigger carries no object, so it cannot read a group with a batch word
/// either.
#[test]
fn a_step_trigger_with_the_group_is_still_refused() {
    let event = TriggerEvent::Step {
        step: Step::Upkeep,
        players: PlayerSet::One(PlayerRef::You),
    };
    let bare = layout::compile(&counts_the_group(event.clone()), &Subtypes::default());
    assert!(bare.is_err(), "a step trigger carries no object");
    let batched = layout::compile(
        &counts_the_group(TriggerEvent::Batch(Box::new(event))),
        &Subtypes::default(),
    );
    assert!(batched.is_err(), "a batch of step events carries no object");
}
