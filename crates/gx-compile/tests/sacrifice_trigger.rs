//! A sacrifice trigger compiles (#2416; CR 701.21a, 603.10a):
//! `TriggerEvent::Sacrifices` is an `On::Sacrifice` row with the sacrificer's
//! seat relation, and it looks back at the sacrificed permanent.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::TriggerEvent;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{Filter, ObjRef, PlayerRef, PlayerSet};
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

/// CR 701.21a: the row's event and seat relation, and CR 603.10a its look-back.
#[test]
fn the_row_hears_a_sacrifice_of_its_seat_relation() {
    let st = Subtypes::default();
    for (players, want) in [
        (PlayerSet::One(PlayerRef::You), seat::YOU),
        (PlayerSet::Opponents(PlayerRef::You), seat::OPPONENT),
        (PlayerSet::All, seat::ANY),
    ] {
        let ev = TriggerEvent::Sacrifices {
            players,
            objects: Filter::Any,
        };
        let row = layout::trigger_row(&ev, &body(), &st).expect("the row compiles");
        assert_eq!(row.on, On::Sacrifice);
        assert_eq!(row.seat, want);
        assert!(row.on.looks_back(), "CR 603.10a: the row looks back");
    }
}

/// The object filter is the row's: "this" is the source relation.
#[test]
fn the_row_keeps_its_object_filter() {
    let st = Subtypes::default();
    let ev = |objects| TriggerEvent::Sacrifices {
        players: PlayerSet::One(PlayerRef::You),
        objects,
    };
    let this = layout::trigger_row(&ev(Filter::SameObject(ObjRef::Source)), &body(), &st)
        .expect("the row compiles");
    let any = layout::trigger_row(&ev(Filter::Any), &body(), &st).expect("the row compiles");
    assert_ne!(this.this, any.this, "the source relation is the row's");
}

/// CR 701.17a, 603.6c: a mill's row has its own event, with the seat relation of the player who mills, and
/// is no look-back: the card is read where it went.
#[test]
fn the_row_hears_a_mill_of_its_seat_relation() {
    let st = Subtypes::default();
    for (players, want) in [
        (PlayerSet::One(PlayerRef::You), seat::YOU),
        (PlayerSet::Opponents(PlayerRef::You), seat::OPPONENT),
        (PlayerSet::All, seat::ANY),
    ] {
        let ev = TriggerEvent::Mills {
            players,
            cards: Filter::Any,
            by_player: false,
        };
        let row = layout::trigger_row(&ev, &body(), &st).expect("the row compiles");
        assert_eq!((row.on, row.seat), (On::Mills, want));
        assert!(!row.on.looks_back());
    }
}
