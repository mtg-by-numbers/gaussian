//! The core-rules seam's appended IR variants are reachable (CR 607.2a,
//! 707.2, 613.1a; D-LABEL): each compiles a hand-built ability and is refused
//! by its own stub's name; the lane that builds it (CORE-2, CORE-4) replaces
//! the assertion with its own proof.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::routine::compile;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::change::Change;
use gx_ir::continuous::Continuous;
use gx_ir::effect::{Body, Effect, Recipient};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, Zone};
use gx_ir::statics::{Scope, StaticAbility};

/// The refusal compiling a card with `ability` alone produces, `None` when it
/// compiles.
fn face(ability: Ability) -> Option<String> {
    let card = Card {
        types: vec![CardType::Artifact],
        abilities: vec![ability],
        ..Card::default()
    };
    layout::compile(&card, &Subtypes::default()).err()
}

/// A static ability over `scope` making `change`.
fn static_of(scope: Scope, change: Change) -> Ability {
    Ability::Static(StaticAbility {
        scope,
        changes: vec![change],
        cond: None,
    })
}

/// The refusal compiling `effect` alone produces, `None` when it compiles.
fn refusal(effect: Effect) -> Option<String> {
    let body = Body {
        targets: Vec::new(),
        effects: vec![effect],
        ..Default::default()
    };
    compile(&body, &Subtypes::default()).err()
}

/// CR 607.2a: `Filter::ExiledWith` is a test of one object where a routine matches a list, so a
/// continuous effect of a resolution finds its cards by it. A static's walk reads no link rows and
/// refuses. The set read of a move out of exile is `tests/linked_exile.rs`'s.
#[test]
fn exiled_with_is_matched_by_a_routine_and_refuses_in_a_static() {
    let set = |zone| ObjSet::Zone {
        zone,
        players: None,
        filter: Filter::ExiledWith { link: 0 },
    };
    let bigger = || Change::Times { power: 2, toughness: 2 };
    let effect = Effect::Continuous(Continuous {
        duration: gx_ir::continuous::Duration::EndOfTurn,
        changes: vec![bigger()],
        on: Recipient::Objects(set(Zone::Exile)),
    });
    assert_eq!(refusal(effect), None);
    let got = face(static_of(Scope::Objects(set(Zone::Battlefield)), bigger()));
    assert_eq!(got.as_deref(), Some("engine:history filter in a static"));
}

/// `Change::CopyOf` as a static (CR 707.2, 613.1a): a walk part has no
/// `COPY_VALUE`, so a static copy still refuses. CORE-4's own proof for the
/// resolving effect is `tests/copy_of.rs`.
#[test]
fn copy_of_static_refuses() {
    let got = face(static_of(Scope::This, Change::CopyOf(ObjRef::Source, Box::default())));
    assert_eq!(got.as_deref(), Some("engine:copy of not built"));
}
