//! The row of an event that a spell or ability causes (`gx_ir::flow::Cond::Caused`, CR 603.2, 608.2), and the
//! first card a player cycles in a turn (CR 702.29c).
//!
//! The cards are invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, TriggerRow};
use gx_ir::ability::{Ability, PlayerDeed, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, PlayerRef, PlayerSet};
use gx_ir::flow::{CausedBy, Cond};
use gx_ir::value::Value;
use gx_prog::spell::{On, cond, seat};

const YOU: PlayerSet = PlayerSet::One(PlayerRef::You);

/// The row of "whenever `event`, you gain 1 life", with `lead` before the body.
fn row(event: TriggerEvent, lead: Option<Cond>) -> Result<TriggerRow, String> {
    let lead = lead.map(|c| Effect::Intervening(Cond::OnEvent(Box::new(c))));
    let effects = lead
        .into_iter()
        .chain([Effect::GainLife(YOU, Value::Fixed(1))])
        .collect();
    let card = Card {
        types: vec![CardType::Enchantment],
        abilities: vec![Ability::Triggered {
            event,
            body: Body {
                effects,
                ..Default::default()
            },
        }],
        ..Card::default()
    };
    layout::compile(&card, &Subtypes::default()).map(|r| r.triggers[0].clone())
}

fn shuffles() -> TriggerEvent {
    TriggerEvent::Does(PlayerDeed::Shuffles, PlayerSet::All)
}

/// CR 603.2: who controls the cause is the value of the row, and no filter is asked.
#[test]
fn who_controls_the_cause_is_the_rows_value() {
    for (by, value) in [
        (CausedBy::Anyone, i16::from(seat::ANY)),
        (CausedBy::You, i16::from(seat::YOU)),
        (CausedBy::Opponent, i16::from(seat::OPPONENT)),
        (CausedBy::EventPlayer, cond::CAUSED_BY),
    ] {
        let row = row(shuffles(), Some(Cond::Caused(by, None))).expect("compiles");
        assert_eq!(row.on, On::Shuffles);
        assert_eq!(row.seat, seat::ANY);
        assert_eq!((row.cond.kind, row.cond.value), (cond::CAUSED, value));
    }
}

/// CR 603.2, 605.3b: a spell that is described sets the bit that asks for an object on the stack.
#[test]
fn a_spell_that_is_described_is_tested() {
    let spell = Some(Box::new(Filter::Spell));
    let row = row(
        TriggerEvent::GainsLife(YOU),
        Some(Cond::Caused(CausedBy::Anyone, spell)),
    )
    .expect("compiles");
    assert_eq!(row.on, On::GainLife);
    assert_eq!(row.cond.kind, cond::CAUSED);
    assert_eq!(row.cond.value, i16::from(seat::ANY) | cond::CAUSED_IS);
}

/// CR 603.2: "its controller" is asked of an event that names the player it happens to.
#[test]
fn its_controller_of_another_event_refuses() {
    let c = Cond::Caused(CausedBy::EventPlayer, None);
    let why = row(TriggerEvent::GainsLife(YOU), Some(c)).expect_err("refuses");
    assert_eq!(why, "engine:its controller of an event of no player");
}

/// CR 702.29c, 603.2: "whenever you cycle a card for the first time each turn" is a count of the turn's
/// cycled cards, and not a mark on the ability.
#[test]
fn the_first_cycled_card_of_a_turn_is_counted() {
    let cycle = |players| {
        TriggerEvent::NthEachTurn(
            Box::new(TriggerEvent::Discarded {
                players,
                cards: Filter::Any,
                cycled: true, by_player: false,
            }),
            1,
        )
    };
    let first = row(cycle(YOU), None).expect("compiles");
    assert_eq!(first.on, On::Discard);
    assert_eq!((first.cond.kind, first.cond.value), (cond::TALLY_NTH, 1));
    assert!(row(cycle(PlayerSet::All), None).is_err());
}
