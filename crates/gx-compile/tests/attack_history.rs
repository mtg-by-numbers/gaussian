//! The attack-history trigger's body compiles (M1Z-12; CR 508.7a, 603.4,
//! 608.2c): "draw a card if none of the attackers attacked you" is a count of
//! the attacking creatures that attacked the controller this combat, compared
//! with zero, and a draw for the event's player. The IR is the one
//! `gx-front`'s `attack_history` test pins for the release card; the counted
//! filter reads the declared defender (`AttackedControllerThisCombat`).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::TriggerEvent;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value};

/// The attackers on the battlefield that attacked the controller.
fn attackers(filter: Filter) -> Value {
    Value::Count(Box::new(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![Filter::Permanent, filter, Filter::Attacking]),
    }))
}

/// "Whenever a creature attacks you, if none of the attackers attacked you,
/// the event's player draws a card." The trigger event is a stand-in that
/// isolates the body: the real card's counted attack batch is not in the IR.
fn body(filter: Filter, to: PlayerRef) -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![Effect::If {
            cond: Cond::Compare(attackers(filter), Cmp::Eq, Value::Fixed(0)),
            then: vec![Effect::Draw(PlayerSet::One(to), Value::Fixed(1))],
            otherwise: Vec::new(),
        }],
        ..Default::default()
    }
}

fn event() -> TriggerEvent {
    TriggerEvent::AttacksDefender {
        attackers: Filter::Type(CardType::Creature),
        walkers: false,
    }
}

/// The routine compiles, and the count reads the declared defender: the same
/// body without the history atom compiles to a different routine.
#[test]
fn the_counted_history_body_compiles_and_reads_the_defender() {
    let st = Subtypes::default();
    let with = layout::trigger_row(
        &event(),
        &body(
            Filter::AttackedControllerThisCombat,
            PlayerRef::EventSubject,
        ),
        &st,
    )
    .expect("the trigger compiles");
    let without = layout::trigger_row(&event(), &body(Filter::Any, PlayerRef::EventSubject), &st)
        .expect("the trigger compiles");
    assert_ne!(with.words, without.words, "the atom is in the constants");
    assert!(!with.ops.is_empty());
}

/// The recipient is the event's player, not the controller: another recipient
/// compiles to another routine.
#[test]
fn the_draw_goes_to_the_events_player() {
    let st = Subtypes::default();
    let row = |to| {
        layout::trigger_row(
            &event(),
            &body(Filter::AttackedControllerThisCombat, to),
            &st,
        )
        .expect("the trigger compiles")
    };
    assert_ne!(
        row(PlayerRef::EventSubject).ops,
        row(PlayerRef::You).ops,
        "the event's player is not the controller"
    );
}
