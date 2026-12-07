//! "At the beginning of the upkeep of enchanted creature's controller"
//! (CR 603.2, 303.4): a step trigger whose player is the controller of the
//! object the source is attached to compiles to the step row with
//! `seat::HOST_CONTROLLER`, which `gx-core::trigger::program` tests against
//! the step's seat. Another player relation still refuses
//! `engine:trigger player`.
//!
//! The cards are invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::{Ability, Step, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::effect::{Body, Counter, Effect};
use gx_ir::filter::{CardType, ObjRef, ObjSet, PlayerRef, PlayerSet};
use gx_ir::value::Value;
use gx_prog::spell::{On, seat};

/// "At the beginning of the upkeep of `players`, that player loses 1 life."
fn row_of(players: PlayerSet) -> Result<(On, u8), String> {
    let card = Card {
        types: vec![CardType::Enchantment],
        abilities: vec![Ability::Triggered {
            event: TriggerEvent::Step {
                step: Step::Upkeep,
                players,
            },
            body: Body {
                targets: Vec::new(),
                effects: vec![Effect::LoseLife(
                    PlayerSet::One(PlayerRef::EventSubject),
                    Value::Fixed(1),
                )],
                ..Default::default()
            },
        }],
        ..Card::default()
    };
    layout::compile(&card, &Subtypes::default()).map(|r| (r.triggers[0].on, r.triggers[0].seat))
}

#[test]
fn the_enchanted_objects_controllers_upkeep_is_a_host_row() {
    let (on, s) = row_of(PlayerSet::One(PlayerRef::ControllerOf(
        ObjRef::AttachedToSource,
    )))
    .expect("compiles");
    assert_eq!(on, row_of(PlayerSet::All).expect("compiles").0);
    assert_eq!(s, seat::HOST_CONTROLLER);
}

/// "At the beginning of the upkeep of `players`, put a -1/-1 counter on that
/// creature": the body reads the event group, the enchanted object.
fn group_row_of(players: PlayerSet) -> Result<(u8, u8), String> {
    let card = Card {
        types: vec![CardType::Enchantment],
        abilities: vec![Ability::Triggered {
            event: TriggerEvent::Step {
                step: Step::Upkeep,
                players,
            },
            body: Body {
                targets: Vec::new(),
                effects: vec![Effect::AddCounters {
                    on: ObjSet::EventGroup,
                    counter: Counter::MinusOne,
                    count: Value::Fixed(1),
                }],
                ..Default::default()
            },
        }],
        ..Card::default()
    };
    layout::compile(&card, &Subtypes::default()).map(|r| (r.triggers[0].seat, r.triggers[0].this))
}

#[test]
fn the_enchanted_creature_is_that_creature_in_the_body() {
    let (s, this) = group_row_of(PlayerSet::One(PlayerRef::ControllerOf(
        ObjRef::AttachedToSource,
    )))
    .expect("the host row reads its one-object group");
    assert_eq!(s, seat::HOST_CONTROLLER);
    assert_ne!(this & gx_prog::spell::this::GROUP, 0);
    assert_eq!(this & gx_prog::spell::this::BATCH, 0);
}

#[test]
fn another_step_row_still_carries_no_group() {
    assert_eq!(
        group_row_of(PlayerSet::One(PlayerRef::You)).err(),
        Some("engine:event group without a batch of objects".to_owned())
    );
}

#[test]
fn another_objects_controller_still_refuses() {
    assert_eq!(
        row_of(PlayerSet::One(PlayerRef::ControllerOf(ObjRef::Source))).err(),
        Some("engine:trigger player".to_owned())
    );
}
