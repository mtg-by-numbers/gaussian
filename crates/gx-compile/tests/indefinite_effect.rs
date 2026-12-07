//! A continuous effect with no stated end compiles to `ADD_EFFECT` with the
//! indefinite duration code, not the end-of-turn one (CR 611.2a, 611.2b).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::change::Change;
use gx_ir::continuous::{Continuous, Duration};
use gx_ir::effect::{Body, Effect, Players, Recipient, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, Zone};
use gx_prog::op::Opcode;

fn spell(duration: Duration) -> Card {
    Card {
        types: vec![CardType::Instant],
        abilities: vec![Ability::Spell(Body {
            targets: vec![Target {
                kind: TargetKind::Object(Zone::Battlefield),
                filter: Filter::Type(CardType::Creature),
                players: Players::All,
            }],
            effects: vec![Effect::Continuous(Continuous {
                duration,
                changes: vec![Change::Double],
                on: Recipient::Target(0),
            })],
            ..Default::default()
        })],
        ..Card::default()
    }
}

/// The duration operand of the routine's `ADD_EFFECT`.
fn duration_of(d: Duration) -> u16 {
    let row = compile(&spell(d), &Subtypes::default()).expect("compiles");
    let add = row
        .ops
        .iter()
        .find(|o| o.is(Opcode::AddEffect))
        .expect("an ADD_EFFECT");
    add.c
}

#[test]
fn indefinite_and_end_of_turn_write_different_duration_codes() {
    assert_eq!(duration_of(Duration::EndOfTurn), 1, "end of turn (514.2)");
    assert_eq!(duration_of(Duration::Indefinite), 0, "no end (611.2a)");
}
