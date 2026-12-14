//! Compiling "whenever you cast a spell that targets this creature" and "when
//! this creature is turned face up" (`gx_compile::layout`,
//! `layout::targeting`; CR 115.9b, 601.2, 708.8). The first is the plain cast
//! row (`On::Cast`) with the caster's relation and the spell filter, and a
//! trigger-time `cond::SPELL_TARGETS` over the targets' filter; an
//! intervening "if" beside it refuses (the row has one condition). The second
//! is the `On::TurnedFaceUp` row about the object it names.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::TriggerEvent;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{Filter, ObjRef, PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::value::Value as Num;
use gx_prog::filter::{Candidate, FilterCx, atom, test};
use gx_prog::spell::{On, cond, seat, this};

fn body(effects: Vec<Effect>) -> Body {
    Body {
        targets: Vec::new(),
        effects,
        ..Default::default()
    }
}

fn gain() -> Effect {
    Effect::GainLife(PlayerSet::One(PlayerRef::You), Num::Fixed(2))
}

fn heroic() -> TriggerEvent {
    TriggerEvent::CastTargeting {
        players: PlayerSet::One(PlayerRef::You),
        spells: Filter::Any,
        targets: Filter::SameObject(ObjRef::Source),
    }
}

/// CR 115.9b: the cast row with a target test that holds for the source.
#[test]
fn heroic_is_the_cast_row_with_a_target_test() {
    let row = layout::trigger_row(&heroic(), &body(vec![gain()]), &Subtypes::default())
        .expect("the trigger compiles");
    assert_eq!(row.on, On::Cast);
    assert_eq!(row.seat, seat::YOU);
    assert_eq!(row.this & this::RELATION_MASK, this::ANY);
    assert_eq!(row.cond.kind, cond::SPELL_TARGETS);
    let f = &row.cond.filter;
    assert!(
        f.atoms[..usize::from(f.atoms_n)]
            .iter()
            .any(|a| a.kind == atom::SOURCE),
        "the target test names the source: {f:?}"
    );
    let cx = FilterCx {
        source: 7,
        ..FilterCx::EMPTY
    };
    let at = |obj| Candidate {
        obj,
        ..Candidate::default()
    };
    assert!(test(f, &at(7), &cx), "the source passes");
    assert!(!test(f, &at(9), &cx), "another object does not");
}

#[test]
fn heroic_with_an_intervening_if_refuses() {
    let effects = vec![Effect::Intervening(Cond::Kicked), gain()];
    let r = layout::trigger_row(&heroic(), &body(effects), &Subtypes::default());
    assert_eq!(
        r.err(),
        Some("engine:spell targets with a condition".to_owned())
    );
}

/// CR 708.8: the turned-face-up row about the source, with no condition.
#[test]
fn turned_face_up_is_its_own_row() {
    let ev = TriggerEvent::TurnedFaceUp(Filter::SameObject(ObjRef::Source));
    let row = layout::trigger_row(&ev, &body(vec![gain()]), &Subtypes::default())
        .expect("the trigger compiles");
    assert_eq!(row.on, On::TurnedFaceUp);
    assert_eq!(row.this & this::RELATION_MASK, this::SOURCE);
    assert_eq!(row.cond.kind, cond::NONE);
}

/// CR 707.10d: "targets only a single" is the same cast row, its target test
/// asking that every target be the one object that passes.
#[test]
fn only_a_single_target_is_the_same_row_with_the_only_value() {
    let ev = TriggerEvent::CastTargetingOnly {
        players: PlayerSet::One(PlayerRef::You),
        spells: Filter::Any,
        targets: Filter::SameObject(ObjRef::Source),
    };
    let row = layout::trigger_row(&ev, &body(vec![gain()]), &Subtypes::default())
        .expect("the trigger compiles");
    assert_eq!((row.on, row.seat), (On::Cast, seat::YOU));
    assert_eq!(row.cond.kind, cond::SPELL_TARGETS);
    assert_eq!(row.cond.value, cond::ONLY_TARGET);
}
