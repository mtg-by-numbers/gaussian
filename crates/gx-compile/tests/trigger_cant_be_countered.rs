//! Compiling a triggered ability that can't be countered (CR 603.1a, 101.2):
//! the body's flag is the trigger row's, and a body without it stays
//! counterable. `Program::trigger_cant_be_countered` reads the row.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::{Step, TriggerEvent};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_ir::value::Value as Num;

fn upkeep() -> TriggerEvent {
    TriggerEvent::Step {
        step: Step::Upkeep,
        players: PlayerSet::One(PlayerRef::You),
    }
}

/// "At the beginning of your upkeep, you gain 2 life" with the body's flag `flag`.
fn row(flag: bool) -> layout::TriggerRow {
    let body = Body {
        effects: vec![Effect::GainLife(
            PlayerSet::One(PlayerRef::You),
            Num::Fixed(2),
        )],
        cant_be_countered: flag,
        ..Default::default()
    };
    layout::trigger_row(&upkeep(), &body, &Subtypes::default())
        .expect("the trigger compiles")
}

/// CR 603.1a: the flag the lowering sets on the body reaches the row.
#[test]
fn the_bodys_flag_is_the_rows() {
    assert!(row(true).cant_be_countered);
}

/// CR 603.1a: a trigger whose text does not say it can be countered.
#[test]
fn a_plain_trigger_can_be_countered() {
    assert!(!row(false).cant_be_countered);
}
