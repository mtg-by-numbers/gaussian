//! A trigger's player event subject reads as `ctx.event_a` (D-M5; CR 603.2,
//! 603.7c): "whenever an opponent draws, that player loses 1 life" compiles
//! its `LOSE_LIFE` against the seat the event names. The same body on a spell
//! names a player no event carries and is refused
//! (`engine:event subject outside a trigger`).
//!
//! The card is invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::Zone;
use gx_ir::filter::{CardType, PlayerRef, PlayerSet};
use gx_ir::value::Value;
use gx_prog::op::{Instr, Opcode};

/// "That player loses 1 life."
fn that_player_loses_one() -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![Effect::LoseLife(
            PlayerSet::One(PlayerRef::EventSubject),
            Value::Fixed(1),
        )],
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

/// "Whenever an opponent draws a card."
fn an_opponent_draws() -> TriggerEvent {
    TriggerEvent::Draws(PlayerSet::Opponents(PlayerRef::You))
}

#[test]
fn the_trigger_reads_the_events_player_from_the_context() {
    let card = card_with(vec![Ability::Triggered {
        event: an_opponent_draws(),
        body: that_player_loses_one(),
    }]);
    let row = layout::compile(&card, &Subtypes::default()).expect("the trigger compiles");
    assert_eq!(row.triggers.len(), 1);
    let ops: Vec<Instr> = row.triggers[0]
        .ops
        .iter()
        .map(|o| Instr::decode(*o).expect("a compiled op decodes"))
        .collect();
    let loss = ops
        .iter()
        .find(|i| i.op == Opcode::LoseLife)
        .expect("the body loses life");
    assert_eq!(loss.to_string(), "LOSE_LIFE ctx.event_a, #1");
}

/// An object event names its object's controller (CR 603.2, 603.10a), so a
/// body that reads "that player" compiles for it too: "whenever a creature
/// enters, that player loses 1 life".
#[test]
fn an_object_event_trigger_reads_the_events_player_from_the_context() {
    let card = card_with(vec![Ability::Triggered {
        event: TriggerEvent::ZoneChange {
            from: None,
            to: Zone::Battlefield,
            objects: gx_ir::filter::Filter::Any,
        },
        body: that_player_loses_one(),
    }]);
    let row = layout::compile(&card, &Subtypes::default()).expect("the trigger compiles");
    let ops: Vec<Instr> = row.triggers[0]
        .ops
        .iter()
        .map(|o| Instr::decode(*o).expect("a compiled op decodes"))
        .collect();
    let loss = ops
        .iter()
        .find(|i| i.op == Opcode::LoseLife)
        .expect("the body loses life");
    assert_eq!(loss.to_string(), "LOSE_LIFE ctx.event_a, #1");
}

/// A batch trigger fires once for the whole batch ("one or more", CR 603.2c),
/// so the event it names is not one player's: "that player" has no referent
/// and the row is refused.
#[test]
fn a_batch_trigger_that_reads_the_events_player_is_refused() {
    let card = card_with(vec![Ability::Triggered {
        event: TriggerEvent::Batch(Box::new(an_opponent_draws())),
        body: that_player_loses_one(),
    }]);
    let err = layout::compile(&card, &Subtypes::default()).expect_err("a batch names no player");
    assert_eq!(err, "engine:event subject on a batch trigger");
}

#[test]
fn the_same_body_on_a_spell_is_refused() {
    let card = card_with(vec![Ability::Spell(that_player_loses_one())]);
    let err = layout::compile(&card, &Subtypes::default()).expect_err("a spell has no event");
    assert_eq!(err, "engine:event subject outside a trigger");
}
