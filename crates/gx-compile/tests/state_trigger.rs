//! A state trigger (`TriggerEvent::State`, CR 603.8) compiles to an `On::State`
//! row whose condition is the source's own count of counters; any other state
//! filter refuses by name.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::effect::{Body, Counter, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, PlayerRef, PlayerSet};
use gx_ir::value::{Cmp, Value};
use gx_prog::spell::{On, cond};

fn counters(n: i32) -> Filter {
    Filter::Counters {
        kind: gx_front::lower::lanes::m1_l25::counter_id(Counter::Page),
        cmp: Cmp::Ge,
        value: Value::Fixed(n),
    }
}

fn state_card(f: Filter) -> Card {
    Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Triggered {
            event: TriggerEvent::State(f),
            body: Body {
                targets: Vec::new(),
                effects: vec![Effect::GainLife(
                    PlayerSet::One(PlayerRef::You),
                    Value::Fixed(4),
                )],
                ..Default::default()
            },
        }],
        ..Card::default()
    }
}

fn own(f: Filter) -> Filter {
    Filter::AllOf(vec![f, Filter::SameObject(ObjRef::Source)])
}

/// CR 603.8: the row hears no event and tests the source's counters.
#[test]
fn the_row_is_a_state_row_over_the_sources_counters() {
    let row = compile(&state_card(own(counters(4))), &Subtypes::default()).expect("compiles");
    let t = &row.triggers[0];
    assert_eq!(t.on, On::State);
    assert_eq!(t.cond.kind, cond::SOURCE);
}

/// Any other state filter is no count of the source's counters: refused by name.
#[test]
fn another_state_filter_refuses() {
    let err = compile(&state_card(own(Filter::Any)), &Subtypes::default()).err();
    assert_eq!(err.as_deref(), Some("engine:state trigger filter"));
    let err = compile(&state_card(counters(4)), &Subtypes::default()).err();
    assert_eq!(err.as_deref(), Some("engine:state trigger filter"));
}
