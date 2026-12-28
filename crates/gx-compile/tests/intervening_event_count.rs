//! An intervening "if" that counts the objects in the zone of the player the
//! event names ("if that player has two or fewer cards in hand", CR 603.4,
//! 108.3) compiles to the trigger row's `cond::EVENT_COUNT`: the count's
//! filter carries "you own", read with that player as "you" when the event
//! occurs. A trigger whose event names no player in its own row (an object
//! event) still refuses `engine:set of another player's zone`.
//!
//! The cards are invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::{Ability, Step, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value};
use gx_prog::filter::{cmp, patch};
use gx_prog::spell::cond;

/// "If that player has `n` or fewer cards in hand, that player loses 2 life"
/// on `event`.
fn card(event: TriggerEvent, n: i32) -> Card {
    let hand = ObjSet::Zone {
        zone: Zone::Hand,
        players: Some(PlayerSet::One(PlayerRef::EventSubject)),
        filter: Filter::Card,
    };
    Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Triggered {
            event,
            body: Body {
                targets: Vec::new(),
                effects: vec![
                    Effect::Intervening(Cond::Compare(
                        Value::Count(Box::new(hand)),
                        Cmp::Le,
                        Value::Fixed(n),
                    )),
                    Effect::LoseLife(PlayerSet::One(PlayerRef::EventSubject), Value::Fixed(2)),
                ],
                ..Default::default()
            },
        }],
        ..Card::default()
    }
}

#[test]
fn that_players_hand_is_an_event_count() {
    let upkeep = TriggerEvent::Step {
        step: Step::Upkeep,
        players: PlayerSet::Opponents(PlayerRef::You),
    };
    let r = layout::compile(&card(upkeep, 2), &Subtypes::default()).expect("compiles");
    let c = r.triggers[0].cond;
    assert_eq!((c.kind, c.cmp, c.value), (cond::EVENT_COUNT, cmp::LE, 2));
    // "That player owns it": a clause with the owner patch, read against the
    // event's seat.
    let clauses = &c.filter.clauses[..usize::from(c.filter.n)];
    assert!(clauses.iter().any(|k| k.patch == patch::OWNER_EQ));
}

#[test]
fn an_object_event_still_refuses() {
    let dies = TriggerEvent::Attacks(Filter::Type(CardType::Creature));
    assert_eq!(
        layout::compile(&card(dies, 2), &Subtypes::default()).err(),
        Some("engine:intervening if of that player".to_owned())
    );
}
