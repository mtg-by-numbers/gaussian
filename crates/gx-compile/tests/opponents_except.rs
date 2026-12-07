//! "Each opponent other than that player" (`PlayerSet::OpponentsExcept`; CR
//! 102.3, 603.2) compiles to the opponents' seat loop whose body skips the
//! seat the trigger's event names: the damage op follows the skip, so the
//! named seat is not dealt it. On a spell the event player has no referent
//! and the row is refused. Another player's opponents stay refused elsewhere.
//!
//! The card is invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::effect::{Body, Effect, Recipient};
use gx_ir::filter::{CardType, PlayerRef, PlayerSet};
use gx_ir::value::Value;
use gx_prog::op::{Instr, Opcode};

/// "It deals 4 damage to each opponent other than that player."
fn four_to_the_other_opponents() -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![Effect::Damage {
            to: Recipient::Players(PlayerSet::OpponentsExcept(PlayerRef::EventSubject)),
            amount: Value::Fixed(4),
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
fn the_loop_skips_the_seat_the_event_names() {
    let card = card_with(vec![Ability::Triggered {
        event: TriggerEvent::Draws(PlayerSet::Opponents(PlayerRef::You)),
        body: four_to_the_other_opponents(),
    }]);
    let row = layout::compile(&card, &Subtypes::default()).expect("the trigger compiles");
    let ops: Vec<String> = row.triggers[0]
        .ops
        .iter()
        .map(|o| {
            Instr::decode(*o)
                .expect("a compiled op decodes")
                .to_string()
        })
        .collect();
    let find = |op: Opcode| {
        row.triggers[0]
            .ops
            .iter()
            .position(|o| Instr::decode(*o).expect("decodes").op == op)
            .unwrap_or_else(|| panic!("no {op:?} in {ops:?}"))
    };
    let (each, eq, hit) = (
        find(Opcode::ForEachSeat),
        find(Opcode::Eq),
        find(Opcode::DealDamage),
    );
    assert!(each < eq && eq < hit, "{ops:?}");
    assert!(ops[each].contains("#1,"), "the opponents' loop: {ops:?}");
    assert!(ops[eq].ends_with("ctx.event_a"), "the named seat: {ops:?}");
}

#[test]
fn on_a_spell_there_is_no_event_player() {
    let card = card_with(vec![Ability::Spell(four_to_the_other_opponents())]);
    let err = layout::compile(&card, &Subtypes::default()).expect_err("a spell has no event");
    assert_eq!(err, "engine:event subject outside a trigger");
}

/// The all-at-once discard has no skip: it stays refused by name.
#[test]
fn other_uses_of_the_set_stay_refused() {
    let card = card_with(vec![Ability::Triggered {
        event: TriggerEvent::Draws(PlayerSet::Opponents(PlayerRef::You)),
        body: Body {
            targets: Vec::new(),
            effects: vec![Effect::Discard(Box::new(gx_ir::discard::Discard::Cards {
                players: PlayerSet::OpponentsExcept(PlayerRef::EventSubject),
                count: Value::Fixed(1),
                random: false,
            }))],
            ..Default::default()
        },
    }]);
    let err = layout::compile(&card, &Subtypes::default()).expect_err("refused");
    assert_eq!(err, "engine:opponents of another player");
}
