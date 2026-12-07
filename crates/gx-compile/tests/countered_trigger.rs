//! A countered-spell trigger compiles (CORE-5; CR 701.6a, 603.10e):
//! `TriggerEvent::Countered` is an `On::Countered` row with the caster's seat
//! relation, the spell filter as the row's filter, and a look-back (the spell
//! is tested as it was on the stack).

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

fn countered(players: PlayerSet, spells: Filter) -> TriggerEvent {
    TriggerEvent::Countered { players, spells }
}

/// CR 701.6a: the row's event, seat relation and filter.
#[test]
fn the_row_hears_a_countered_spell_of_its_caster() {
    let st = Subtypes::default();
    for (players, want) in [
        (PlayerSet::One(PlayerRef::You), seat::YOU),
        (PlayerSet::Opponents(PlayerRef::You), seat::OPPONENT),
        (PlayerSet::All, seat::ANY),
    ] {
        let row = layout::trigger_row(&countered(players, Filter::Any), &body(), &st)
            .expect("the row compiles");
        assert_eq!(row.on, On::Countered);
        assert_eq!(row.seat, want);
        assert!(row.on.looks_back(), "CR 603.10e: the row looks back");
    }
    let any = layout::trigger_row(
        &countered(PlayerSet::One(PlayerRef::You), Filter::Any),
        &body(),
        &st,
    )
    .expect("the row compiles");
    let sorcery = layout::trigger_row(
        &countered(
            PlayerSet::One(PlayerRef::You),
            Filter::Type(CardType::Sorcery),
        ),
        &body(),
        &st,
    )
    .expect("the row compiles");
    assert_ne!(any.filter, sorcery.filter, "the spell filter is the row's");
}
