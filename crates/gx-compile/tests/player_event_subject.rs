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

#[test]
fn the_same_body_on_a_spell_is_refused() {
    let card = card_with(vec![Ability::Spell(that_player_loses_one())]);
    let err = layout::compile(&card, &Subtypes::default()).expect_err("a spell has no event");
    assert_eq!(err, "engine:event subject outside a trigger");
}
