//! A loses-the-game or phases-out trigger compiles (#2991; CR 603.9, 603.10b,
//! 603.10f): `TriggerEvent::PlayerLoses` is an `On::PlayerLoses` row with the
//! loser's seat relation, `TriggerEvent::PhasesOut` an `On::PhasesOut` row
//! with the object filter, and both look back.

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

/// CR 603.9: the row's event and seat relation, and CR 603.10f its look-back.
#[test]
fn the_row_hears_a_loss_of_its_seat_relation() {
    let st = Subtypes::default();
    for (players, want) in [
        (PlayerSet::One(PlayerRef::You), seat::YOU),
        (PlayerSet::Opponents(PlayerRef::You), seat::OPPONENT),
        (PlayerSet::All, seat::ANY),
    ] {
        let row = layout::trigger_row(&TriggerEvent::PlayerLoses(players), &body(), &st)
            .expect("the row compiles");
        assert_eq!(row.on, On::PlayerLoses);
        assert_eq!(row.seat, want);
        assert!(row.on.looks_back(), "CR 603.10f: the row looks back");
    }
}

/// CR 603.10b: the phasing permanent's filter is the row's, and it looks back.
#[test]
fn the_row_hears_a_phasing_permanent_by_its_filter() {
    let st = Subtypes::default();
    let this = layout::trigger_row(
        &TriggerEvent::PhasesOut(Filter::SameObject(ObjRef::Source)),
        &body(),
        &st,
    )
    .expect("the row compiles");
    let any = layout::trigger_row(&TriggerEvent::PhasesOut(Filter::Any), &body(), &st)
        .expect("the row compiles");
    assert_eq!(this.on, On::PhasesOut);
    assert!(this.on.looks_back(), "CR 603.10b: the row looks back");
    assert_ne!(this.this, any.this, "the source relation is the row's");
}

/// CR 702.26a, 702.26c, 603.10: a phases-in trigger compiles to `On::PhasesIn`,
/// preserves its object filter relation, and does not look back in time.
#[test]
fn the_row_hears_a_phasing_in_permanent_without_look_back() {
    let st = Subtypes::default();
    let this = layout::trigger_row(
        &TriggerEvent::PhasesIn(Filter::SameObject(ObjRef::Source)),
        &body(),
        &st,
    )
    .expect("the row compiles");
    let any = layout::trigger_row(&TriggerEvent::PhasesIn(Filter::Any), &body(), &st)
        .expect("the row compiles");
    assert_eq!(this.on, On::PhasesIn);
    assert!(
        !this.on.looks_back(),
        "CR 603.10: phases-in checks post-event state, not look-back"
    );
    assert_ne!(this.this, any.this, "the source relation is the row's");
}
