//! The negation of a static's condition (CR 611.3a, 508.1c, 509.1b):
//! `StaticCond::Not` compiles to the inner gate's code and argument with the
//! flag in the count byte, keeps the inner gate's filter beside the row, and
//! refuses by name a gate the walk does not read. Invented statics only.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::statics::{StaticRow, cond, row};
use gx_ir::change::Change;
use gx_ir::filter::{CardType, Filter, Relation};
use gx_ir::rule::Rule;
use gx_ir::statics::{Scope, StaticAbility, StaticCond};

fn compile(c: StaticCond) -> Result<StaticRow, String> {
    let s = StaticAbility {
        scope: Scope::This,
        changes: vec![Change::Rule(Box::new(Rule::CantAttack))],
        cond: Some(StaticCond::Not(Box::new(c))),
    };
    row(&s, &Subtypes::default(), &mut Vec::new())
}

/// The inner gate keeps its code and mask; the count byte carries the flag.
#[test]
fn a_negated_count_keeps_its_code_and_flags_its_count() {
    let r = compile(StaticCond::ControlsAtLeast(CardType::Artifact, 3)).expect("compiles");
    assert_eq!(r.cond, cond::CONTROLS_AT_LEAST);
    assert_eq!(r.arg.1, 3 | cond::NOT);
    assert_ne!(r.arg.0, 0, "the type mask stays");
}

/// A negated life gate is the life code, flagged.
#[test]
fn a_negated_life_gate() {
    let r = compile(StaticCond::LifeAtLeast(10)).expect("compiles");
    assert_eq!((r.cond, r.arg), (cond::LIFE_AT_LEAST, (0, 10 | cond::NOT)));
}

/// The gate's filter rides beside the row as it does unnegated.
#[test]
fn a_negated_filter_gate_keeps_its_filter() {
    let f = Filter::AllOf(vec![
        Filter::Permanent,
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::You),
    ]);
    let r = compile(StaticCond::ControlsWhere {
        filter: Box::new(f),
        n: 2,
    })
    .expect("compiles");
    assert_eq!(
        (r.cond, r.arg),
        (cond::CONTROLS_AT_LEAST, (0, 2 | cond::NOT))
    );
    assert!(r.cond_filter.is_some());
}

/// A count past the flag's reach, a gate the walk does not read and a second
/// negation refuse by name.
#[test]
fn the_rest_refuse() {
    assert_eq!(
        compile(StaticCond::ControlsAtLeast(CardType::Creature, 200)).map(|_| ()),
        Err("engine:static not count".to_owned())
    );
    for inner in [StaticCond::Monarch, StaticCond::NoOtherPower(4)] {
        assert_eq!(
            compile(inner).map(|_| ()),
            Err("engine:static not condition".to_owned())
        );
    }
    let twice = StaticCond::Not(Box::new(StaticCond::LifeAtLeast(3)));
    assert_eq!(
        compile(twice).map(|_| ()),
        Err("engine:static not condition".to_owned())
    );
}

/// CR 102.1, 500.1, 611.3a: a negated "during your turn" carries `NOT` in the
/// count byte so the layer walk can invert it on other players' turns.
#[test]
fn a_negated_during_your_turn_gate() {
    let r = compile(StaticCond::DuringYourTurn).expect("compiles");
    assert_eq!((r.cond, r.arg), (cond::DURING_YOUR_TURN, (0, cond::NOT)));
}

/// CR 205.2a, 709.4, 402.1, 611.3a: the types among a graveyard and a hand's
/// size are gates of their own codes, flagged when negated.
#[test]
fn the_threshold_gates_have_their_own_codes() {
    let r = compile(StaticCond::YardTypesAtLeast(4)).expect("compiles");
    assert_eq!(
        (r.cond, r.arg),
        (cond::YARD_TYPES_AT_LEAST, (0, 4 | cond::NOT))
    );
    let r = compile(StaticCond::HandAtLeast(2)).expect("compiles");
    assert_eq!((r.cond, r.arg), (cond::HAND_AT_LEAST, (0, 2 | cond::NOT)));
    let r = compile(StaticCond::DevotionAtLeast(0b1_0000, 5)).expect("compiles");
    assert_eq!(
        (r.cond, r.arg),
        (cond::DEVOTION_AT_LEAST, (0b1_0000, 5 | cond::NOT))
    );
}
