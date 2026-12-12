//! A leaves-your-graveyard trigger compiles (#4321; CR 603.10a, 404.1):
//! `TriggerEvent::LeavesGraveyard` is an `On::LeaveGraveyard` row with the
//! graveyard owner's seat relation, and it looks back at the card.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::TriggerEvent;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, PlayerRef, PlayerSet};
use gx_ir::value::Value;
use gx_prog::spell::{On, seat};

fn body() -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![Effect::Draw(
            PlayerSet::One(PlayerRef::You),
            Value::Fixed(1),
        )],
        ..Default::default()
    }
}

/// CR 603.10a, 404.1: the row's event and the owner's seat relation; the batch
/// form is the same row with the batch bit.
#[test]
fn the_row_hears_a_graveyard_departure_of_its_seat_relation() {
    let st = Subtypes::default();
    for (players, want) in [
        (PlayerSet::One(PlayerRef::You), seat::YOU),
        (PlayerSet::Opponents(PlayerRef::You), seat::OPPONENT),
        (PlayerSet::All, seat::ANY),
    ] {
        let ev = TriggerEvent::LeavesGraveyard {
            players,
            objects: Filter::Type(CardType::Creature),
        };
        let row = layout::trigger_row(&ev, &body(), &st).expect("the row compiles");
        assert_eq!(row.on, On::LeaveGraveyard);
        assert_eq!(row.seat, want);
        assert!(row.on.looks_back(), "CR 603.10a: the row looks back");
        let one = TriggerEvent::Batch(Box::new(ev));
        let batch = layout::trigger_row(&one, &body(), &st).expect("the batch row compiles");
        assert_eq!(batch.on, On::LeaveGraveyard);
        assert_ne!(batch.this, row.this, "CR 603.2c: the batch bit is the row's");
    }
}
