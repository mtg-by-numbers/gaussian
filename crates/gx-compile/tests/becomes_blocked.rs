//! Compiling "whenever this creature becomes blocked" (`gx_compile::layout`,
//! `layout::blocked`; CR 509.3c): the row is the declaration-of-blockers row
//! (`On::BlockersDeclared`), about the attacker it names, with a trigger-time
//! blocker count of at least one, so it fires once per combat for a blocked
//! attacker and never for an unblocked one. An intervening "if" beside it
//! refuses: the row has one condition.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::TriggerEvent;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{Filter, ObjRef, PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::value::Value as Num;
use gx_prog::filter::cmp;
use gx_prog::spell::{On, cond};

fn body(effects: Vec<Effect>) -> Body {
    Body {
        targets: Vec::new(),
        effects,
        ..Default::default()
    }
}

fn gain() -> Effect {
    Effect::GainLife(PlayerSet::One(PlayerRef::You), Num::Fixed(2))
}

fn blocked() -> TriggerEvent {
    TriggerEvent::BecomesBlocked(Filter::SameObject(ObjRef::Source))
}

#[test]
fn becomes_blocked_is_the_declaration_row_with_a_count_of_one() {
    let row = layout::trigger_row(&blocked(), &body(vec![gain()]), &Subtypes::default())
        .expect("the trigger compiles");
    assert_eq!(row.on, On::BlockersDeclared);
    assert_eq!(row.cond.kind, cond::EVENT_N);
    assert_eq!(row.cond.cmp, cmp::GE);
    assert_eq!(row.cond.value, 1);
}

#[test]
fn becomes_blocked_with_an_intervening_if_refuses() {
    let effects = vec![Effect::Intervening(Cond::Kicked), gain()];
    let r = layout::trigger_row(&blocked(), &body(effects), &Subtypes::default());
    assert_eq!(
        r.err(),
        Some("engine:becomes blocked with a condition".to_owned())
    );
}

/// CR 509.3c, 603.2: the declaration of blockers names the attacker, so a
/// routine that reads "it" or "that creature" (the event group) compiles, as a
/// group of that one attacker.
#[test]
fn a_routine_reading_the_blocked_creature_compiles_with_a_group_row() {
    use gx_ir::filter::ObjSet;
    let read = Effect::AddCounters {
        on: ObjSet::EventGroup,
        counter: gx_ir::effect::Counter::PlusOne,
        count: Num::Fixed(1),
    };
    let ev = TriggerEvent::BecomesBlocked(Filter::Type(gx_ir::filter::CardType::Creature));
    let row = layout::trigger_row(&ev, &body(vec![read]), &Subtypes::default())
        .expect("the group read compiles");
    assert_eq!(row.on, On::BlockersDeclared);
    assert_ne!(row.this & gx_prog::spell::this::GROUP, 0);
    assert_eq!(row.this & gx_prog::spell::this::BATCH, 0);
    assert_eq!(row.cond.kind, cond::EVENT_N);
}

/// CR 508.3f, 509.3g: "attacks and isn't blocked" is the declaration row for
/// an attacker no creature blocks (`On::Unblocked`), with no count condition:
/// the engine tests the blockers and the blocked mark itself.
#[test]
fn attacks_unblocked_is_the_unblocked_row_with_no_condition() {
    let ev = TriggerEvent::AttacksUnblocked(Filter::SameObject(ObjRef::Source));
    let row = layout::trigger_row(&ev, &body(vec![gain()]), &Subtypes::default())
        .expect("the trigger compiles");
    assert_eq!(row.on, On::Unblocked);
    assert_eq!(row.cond.kind, cond::NONE);
}
