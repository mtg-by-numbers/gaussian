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
    };
    compile(&body, &Subtypes::default()).err()
}

/// `Filter::ExiledWith` (CR 607.1, 607.2a): the linked-exile atom of CORE-2.
#[test]
fn exiled_with_refuses() {
    let on = Recipient::Objects(ObjSet::Zone {
        zone: Zone::Exile,
        players: None,
        filter: Filter::ExiledWith { link: 0 },
    });
    let effect = Effect::Continuous(Continuous {
        changes: vec![Change::Double],
        on,
    });
    let got = refusal(effect);
    assert_eq!(got.as_deref(), Some("engine:exiled with not built"));
}

/// `Change::CopyOf` as a static (CR 707.2, 613.1a): the layer 1a part of
/// CORE-4.
#[test]
fn copy_of_static_refuses() {
    let got = face(static_of(Scope::This, Change::CopyOf(ObjRef::Source)));
    assert_eq!(got.as_deref(), Some("engine:copy of not built"));
}

/// `Change::CopyOf` as a resolving effect (CR 707.2, 613.2a).
#[test]
fn copy_of_effect_refuses() {
    let effect = Effect::Continuous(Continuous {
        changes: vec![Change::CopyOf(ObjRef::Source)],
        on: Recipient::Objects(ObjSet::One(ObjRef::Source)),
    });
    let card = Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Spell(Body {
            targets: Vec::new(),
            effects: vec![effect],
        })],
        ..Card::default()
    };
    let got = layout::compile(&card, &Subtypes::default()).err();
    assert_eq!(got.as_deref(), Some("engine:copy of not built"));
}
