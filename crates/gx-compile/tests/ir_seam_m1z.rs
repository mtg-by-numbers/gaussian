//! Seam M1Z-3 (D-LABEL): the appended IR variants of the last M1 tail lanes
//! (M1Z-4 to M1Z-13) are reachable and refused by name, each by its own
//! refusal arm ([`stub`]); the lane that builds a variant replaces that arm
//! and leaves this file alone.
//!
//! Routine-level variants compile a hand-built body; face-level variants
//! (static conditions and changes) compile a hand-built card through
//! `layout::compile`.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::routine::compile;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::change::{Amount, Change};
use gx_ir::effect::{Body, Effect, Recipient};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::flow::Cond;
use gx_ir::statics::{Scope, StaticAbility, StaticCond};
use gx_ir::value::Value;

/// Asserts a seam refusal: `got` is exactly the variant's own `want` while the
/// variant is a stub. Once its lane builds it, the compile succeeds or refuses
/// for another reason (never a "not built"), and this passes, so no lane edits
/// this file. A variant wired to another variant's stub always fails.
#[track_caller]
fn stub(got: Option<String>, want: &str) {
    match got {
        Some(e) if e.ends_with(" not built") => assert_eq!(e, want),
        _ => {}
    }
}

/// The refusal compiling `effect` alone produces, `None` when it compiles.
fn refusal(effect: Effect) -> Option<String> {
    let body = Body {
        targets: Vec::new(),
        effects: vec![effect],
    };
    compile(&body, &Subtypes::default()).err()
}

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

/// A static over the source making `change` while `cond` holds.
fn static_of(cond: Option<StaticCond>, change: Change) -> Ability {
    Ability::Static(StaticAbility {
        scope: Scope::This,
        changes: vec![change],
        cond,
    })
}

/// "+1/+1", the change a conditioned static carries.
fn pump() -> Change {
    Change::Pump {
        power: Amount::Fixed(1),
        toughness: Amount::Fixed(1),
    }
}

/// An `If` on `cond` that gains one life.
fn when(cond: Cond) -> Effect {
    Effect::If {
        cond,
        then: vec![Effect::GainLife(
            PlayerSet::One(PlayerRef::You),
            Value::Fixed(1),
        )],
        otherwise: Vec::new(),
    }
}

/// The static conditions of M1Z-4 and M1Z-5 (CR 726, 607.2a, 611.3a).
#[test]
fn static_conditions_refuse() {
    let cases = [
        (
            StaticCond::HostControllerIsMonarch,
            "engine:host controller is monarch not built",
        ),
        (
            StaticCond::HostControllerNotMonarch,
            "engine:host controller not monarch not built",
        ),
        (
            StaticCond::LinkedCreatureCard(0),
            "engine:linked creature card not built",
        ),
    ];
    for (c, want) in cases {
        stub(face(static_of(Some(c), pump())), want);
    }
}

/// The linked-card changes of M1Z-5 (CR 613.4b, 613.1d), as a static.
#[test]
fn linked_changes_refuse() {
    stub(
        face(static_of(None, Change::SetPtFromLinked(0))),
        "engine:set pt from linked not built",
    );
    stub(
        face(static_of(None, Change::AddTypesFromLinked(0))),
        "engine:add types from linked not built",
    );
}

/// `Effect::ReselectAttack` (M1Z-7, CR 508.7) and `Effect::TapAnyNumber`
/// (M1Z-9, CR 118.12, 701.26a).
#[test]
fn effects_refuse() {
    stub(
        refusal(Effect::ReselectAttack(ObjRef::Source)),
        "engine:reselect attack not built",
    );
    stub(
        refusal(Effect::TapAnyNumber {
            set: ObjSet::One(ObjRef::Source),
            bind: 0,
        }),
        "engine:tap any number not built",
    );
}

/// `Recipient::AttackedBy` (M1Z-10, CR 120.3, 506.3).
#[test]
fn attacked_by_recipient_refuses() {
    stub(
        refusal(Effect::Damage {
            to: Recipient::AttackedBy(ObjRef::Source),
            amount: Value::Fixed(1),
        }),
        "engine:attacked by recipient not built",
    );
}

/// `Filter::AttackedControllerThisCombat` (M1Z-11, CR 508.7a, 506.4).
#[test]
fn attacked_controller_filter_refuses() {
    stub(
        refusal(Effect::Destroy(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::AttackedControllerThisCombat,
        })),
        "engine:attacked controller this combat not built",
    );
}

/// `Cond::EventSubjectIs` (M1Z-13, CR 603.2, 608.2h).
#[test]
fn event_subject_condition_refuses() {
    stub(
        refusal(when(Cond::EventSubjectIs(Filter::Type(CardType::Land)))),
        "engine:event subject condition not built",
    );
}

/// `Effect::SacrificeN` (M1L-21b, CR 701.21a): "each player sacrifices two
/// creatures" refuses by name until its lane builds it.
#[test]
fn sacrifice_n_refuses() {
    let got = refusal(Effect::SacrificeN {
        players: PlayerSet::All,
        set: ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::Type(CardType::Creature),
        },
        count: 2,
    });
    assert!(got.is_some(), "a sacrifice of N compiles before its lane");
    stub(got, "engine:sacrifice n not built");
}
