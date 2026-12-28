//! A becomes-a-target trigger compiles (#2368; CR 603.2, 115.1):
//! `TriggerEvent::BecomesTarget` is an `On::BecomesTarget` row whose seat
//! relation is the targeting spell or ability's controller, and it does not
//! look back.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::TriggerEvent;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{Filter, PlayerRef, PlayerSet};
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

/// CR 603.2: the row's event and `by` seat relation.
#[test]
fn the_row_hears_a_target_by_its_seat_relation() {
    let st = Subtypes::default();
    for (by, want) in [
        (PlayerSet::One(PlayerRef::You), seat::YOU),
        (PlayerSet::Opponents(PlayerRef::You), seat::OPPONENT),
        (PlayerSet::All, seat::ANY),
    ] {
        let ev = TriggerEvent::BecomesTarget {
            objects: Filter::Any,
            by,
            of: Filter::Any,
            names_it: false,
        };
        let row = layout::trigger_row(&ev, &body(), &st).expect("the row compiles");
        assert_eq!(row.on, On::BecomesTarget);
        assert_eq!(row.seat, want);
        assert!(!row.on.looks_back(), "the targeted permanent is live");
    }
}

/// A `by` this engine does not name refuses, never defaulting to any player.
#[test]
fn a_by_that_names_no_seat_relation_refuses() {
    let st = Subtypes::default();
    let ev = TriggerEvent::BecomesTarget {
        objects: Filter::Any,
        by: PlayerSet::One(PlayerRef::ActivePlayer),
        of: Filter::Any,
        names_it: false,
    };
    assert!(layout::trigger_row(&ev, &body(), &st).is_err());
}

/// CR 603.2, 115.1: a becomes-a-target row's event group is the one permanent
/// that was targeted ("that creature"); a body that reads it compiles with the
/// `GROUP` this-bit and without `BATCH`.
#[test]
fn a_body_reading_the_targeted_permanent_compiles() {
    use gx_ir::filter::ObjSet;
    use gx_prog::spell::this;
    let st = Subtypes::default();
    let ev = TriggerEvent::BecomesTarget {
        objects: Filter::Any,
        by: PlayerSet::All,
        of: Filter::Any,
        names_it: false,
    };
    let body = Body {
        effects: vec![Effect::GainLife(
            PlayerSet::One(PlayerRef::You),
            Value::Count(Box::new(ObjSet::EventGroup)),
        )],
        ..Default::default()
    };
    let row = layout::trigger_row(&ev, &body, &st).expect("the group read compiles");
    assert_eq!(row.on, On::BecomesTarget);
    assert_ne!(row.this & this::GROUP, 0);
    assert_eq!(row.this & this::BATCH, 0);
}
