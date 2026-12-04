//! A triggered ability's "the Nth time this turn" row (`TriggerEvent::
//! NthEachTurn`, CR 603.2): the inner event's row plus a trigger-time tally
//! condition (`gx_prog::spell::cond::TALLY_NTH`), and the shapes the engine
//! cannot count — life gained a second or later time in a turn (`engine:nth
//! life gain`) and an event whose occurrences it does not count
//! (`engine:nth each turn`).
//!
//! The cards are invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, PlayerRef, PlayerSet};
use gx_ir::value::Value;
use gx_prog::spell::{On, cond, seat, tally, this};

/// "You gain 1 life."
fn you_gain_one() -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![Effect::GainLife(
            PlayerSet::One(PlayerRef::You),
            Value::Fixed(1),
        )],
    }
}

fn row_of(event: TriggerEvent) -> Result<gx_compile::layout::TriggerRow, String> {
    let card = Card {
        types: vec![CardType::Enchantment],
        abilities: vec![Ability::Triggered {
            event,
            body: you_gain_one(),
        }],
        ..Card::default()
    };
    layout::compile(&card, &Subtypes::default()).map(|r| r.triggers[0].clone())
}

/// "Whenever you draw your second card each turn": the draw row, its seat
/// "you", and the tally condition counting the seat's second draw.
#[test]
fn a_second_draw_each_turn_compiles_to_the_draw_row_and_its_count() {
    let row = row_of(TriggerEvent::NthEachTurn(
        Box::new(TriggerEvent::Draws(PlayerSet::One(PlayerRef::You))),
        2,
    ))
    .expect("the trigger compiles");
    assert_eq!(row.on, On::Draw);
    assert_eq!(row.seat, seat::YOU);
    assert_eq!(row.cond.kind, cond::TALLY_NTH);
    assert_eq!(row.cond.tally_id(), Some(tally::DRAWS));
    assert_eq!(row.cond.value, 2);
}

/// "Whenever you gain life for the first time each turn": count one, on the
/// life tally, which counts points rather than events (CR 119.9).
#[test]
fn a_first_life_gain_each_turn_compiles_to_the_gain_row_and_its_count() {
    let row = row_of(TriggerEvent::NthEachTurn(
        Box::new(TriggerEvent::GainsLife(PlayerSet::One(PlayerRef::You))),
        1,
    ))
    .expect("the trigger compiles");
    assert_eq!(row.on, On::GainLife);
    assert_eq!(row.cond.kind, cond::TALLY_NTH);
    assert_eq!(row.cond.tally_id(), Some(tally::LIFE_GAINED));
    assert_eq!(row.cond.value, 1);
}

/// CR 119.9: the life tally counts points, so "the second time you gain life
/// this turn" is not the tally's `2`: the engine refuses it rather than fire
/// on the wrong event.
#[test]
fn a_second_life_gain_each_turn_refuses() {
    assert_eq!(
        row_of(TriggerEvent::NthEachTurn(
            Box::new(TriggerEvent::GainsLife(PlayerSet::One(PlayerRef::You))),
            2,
        ))
        .err(),
        Some("engine:nth life gain".to_owned())
    );
}

/// CR 603.2: only the events whose occurrences the engine counts, one per
/// card or one per gain, carry a count past one.
#[test]
fn another_event_each_turn_refuses() {
    assert_eq!(
        row_of(TriggerEvent::NthEachTurn(
            Box::new(TriggerEvent::LosesLife(PlayerSet::One(PlayerRef::You))),
            2,
        ))
        .err(),
        Some("engine:nth each turn".to_owned())
    );
    assert_eq!(
        row_of(TriggerEvent::NthEachTurn(
            Box::new(TriggerEvent::Draws(PlayerSet::One(PlayerRef::You))),
            0,
        ))
        .err(),
        Some("engine:nth each turn".to_owned())
    );
}

/// CR 603.2h: "whenever another creature dies, ... This ability triggers only
/// once each turn" is the plain dies row plus the once-each-turn mark, with no
/// tally condition; a row without the limit has no mark.
#[test]
fn a_once_each_turn_trigger_carries_the_mark() {
    let dies = || TriggerEvent::ZoneChange {
        from: Some(gx_ir::filter::Zone::Battlefield),
        to: gx_ir::filter::Zone::Graveyard,
        objects: gx_ir::filter::Filter::Type(CardType::Creature),
    };
    let row = row_of(TriggerEvent::NthEachTurn(Box::new(dies()), 1)).expect("compiles");
    assert_eq!(row.on, On::Die);
    assert_eq!(row.this & this::ONCE_EACH_TURN, this::ONCE_EACH_TURN);
    assert_eq!(row.cond.kind, cond::NONE);
    let plain = row_of(dies()).expect("compiles");
    assert_eq!(plain.this & this::ONCE_EACH_TURN, 0);
    let row = row_of(TriggerEvent::NthEachTurn(
        Box::new(TriggerEvent::LosesLife(PlayerSet::One(PlayerRef::You))),
        1,
    ))
    .expect("compiles");
    assert_eq!(row.this & this::ONCE_EACH_TURN, this::ONCE_EACH_TURN);
}
