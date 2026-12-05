//! Seam M1-IR2: the appended IR variants of the queued M1 briefs are reachable
//! and refused by name, each by its own refusal arm ([`stub`]); the lane that
//! builds a variant replaces that arm and deletes the variant's case here in
//! the same pull request (#2153).
//!
//! Routine-level variants compile a hand-built body; face-level variants
//! (cost parts, the activation condition, trigger events and static
//! changes) compile a hand-built card through `layout::compile`.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::routine::compile;
use gx_ir::ability::{Ability, ActCond, Limits, TriggerEvent};
use gx_ir::arith::Expr;
use gx_ir::card::Card;
use gx_ir::change::Change;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, Effect, Recipient};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Zone};
use gx_ir::flow::{Cond, Measure};
use gx_ir::statics::{Scope, StaticAbility};
use gx_ir::tokens::{CreateTokens, TokenFace};
use gx_ir::value::{Cmp, Value};

/// Asserts a seam refusal: `got` is exactly the variant's own `want`. A
/// variant that compiles (`None`), even to nothing, or refuses for any other
/// reason fails (#2153): the lane that builds it deletes its case here, and a
/// variant wired to another variant's stub fails too.
#[track_caller]
fn stub(got: Option<String>, want: &str) {
    assert_eq!(got.as_deref(), Some(want));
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

/// A battlefield set filtered by `filter`.
fn battlefield(filter: Filter) -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    }
}

/// "You gain `v` life".
fn gain(v: Value) -> Effect {
    Effect::GainLife(PlayerSet::One(PlayerRef::You), v)
}

/// An `If` on `cond` that gains one life.
fn when(cond: Cond) -> Effect {
    Effect::If {
        cond,
        then: vec![gain(Value::Fixed(1))],
        otherwise: Vec::new(),
    }
}

/// An activated ability `{1}` plus `part` that gains one life.
fn activated(part: CostPart, limits: Limits) -> Ability {
    Ability::Activated {
        cost: Cost {
            parts: vec![
                CostPart::Mana(ManaCost {
                    generic: 1,
                    ..ManaCost::default()
                }),
                part,
            ],
        },
        limits,
        body: Body {
            targets: Vec::new(),
            effects: vec![gain(Value::Fixed(1))],
        },
    }
}

/// A triggered ability on `event` that gains one life.
fn triggered(event: TriggerEvent) -> Ability {
    Ability::Triggered {
        event,
        body: Body {
            targets: Vec::new(),
            effects: vec![gain(Value::Fixed(1))],
        },
    }
}

/// A static over the source with one change.
fn static_change(change: Change) -> Ability {
    Ability::Static(StaticAbility {
        scope: Scope::This,
        changes: vec![change],
        cond: None,
    })
}

#[test]
fn routine_effects_refuse() {
    let face = TokenFace::default();
    let tokens = CreateTokens {
        count: Value::Fixed(1),
        who: PlayerRef::You,
        face,
    };
    stub(
        refusal(Effect::CreateTokensTapped(Box::new(tokens))),
        "engine:create tokens tapped not built",
    );
    stub(
        refusal(Effect::ReturnAfter {
            objects: ObjSet::Moved(0),
            until: ObjRef::Source,
        }),
        "engine:return after not built",
    );
}

#[test]
fn numbers_refuse() {
    let cases = [
        (Value::Share(0), "engine:divided share not built"),
        (
            Value::Expr(Box::new(Expr::StartingLife(PlayerRef::You))),
            "engine:starting life not built",
        ),
        (
            Value::Expr(Box::new(Expr::OpponentsWithMore(Measure::Life))),
            "engine:opponents with more not built",
        ),
        (
            Value::Expr(Box::new(Expr::Performed(0))),
            "engine:performed amount not built",
        ),
        (
            Value::Expr(Box::new(Expr::Devotion(1))),
            "engine:devotion not built",
        ),
    ];
    for (v, want) in cases {
        stub(refusal(gain(v)), want);
    }
}

#[test]
fn conditions_refuse() {
    let cases = [
        Cond::OpponentHasMore(Measure::Count(Filter::Type(CardType::Creature))),
        Cond::Monarch(PlayerRef::You),
        Cond::HighestAmong(Prop::ManaValue, Filter::Type(CardType::Artifact)),
        Cond::SubjectHadCounters,
    ];
    for c in cases {
        stub(refusal(when(c)), "engine:condition not built");
    }
}

#[test]
fn objects_after_a_move_refuse() {
    for o in [
        ObjRef::TargetBecame(0),
        ObjRef::SourceBecame,
        ObjRef::EventDestination,
    ] {
        stub(
            refusal(Effect::Damage {
                to: Recipient::Objects(ObjSet::One(o)),
                amount: Value::Fixed(1),
            }),
            "engine:object after a move not built",
        );
    }
}

#[test]
fn filters_refuse() {
    let counters = Filter::Counters {
        kind: 1,
        cmp: Cmp::Ge,
        value: Value::Fixed(4),
    };
    stub(
        refusal(Effect::Destroy(battlefield(counters))),
        "engine:counter filter not built",
    );
    stub(
        refusal(Effect::Destroy(battlefield(
            Filter::DealtDamageToControllerBySource,
        ))),
        "engine:damage history filter not built",
    );
}

#[test]
fn moved_set_refuses() {
    let got = refusal(Effect::GainLife(
        PlayerSet::One(PlayerRef::You),
        Value::Count(Box::new(ObjSet::Moved(0))),
    ));
    stub(got, "engine:moved this way not built");
}

/// `CostPart::Move` is built (tests/move_cost.rs).
#[test]
fn cost_parts_refuse() {
    let artifact = Filter::Type(CardType::Artifact);
    let cases = [
        (
            CostPart::ReduceGenericEach {
                per: 1,
                filter: artifact.clone(),
            },
            "engine:cost reduce each not built",
        ),
        (
            CostPart::ReduceGenericIf {
                amount: 1,
                opponent_controls: (3, artifact),
            },
            "engine:cost reduce if not built",
        ),
    ];
    for (part, want) in cases {
        stub(face(activated(part, Limits::default())), want);
    }
}

/// `ActCond::Controls` is built (tests/activate_only_if.rs).
#[test]
fn activation_conditions_refuse() {
    let cases = [
        (
            ActCond::SharedName {
                n: 3,
                filter: Filter::Type(CardType::Land),
            },
            "engine:activation shared name not built",
        ),
        (
            ActCond::LifeAtLeastAboveStart(7),
            "engine:activation life above start not built",
        ),
    ];
    for (cond, want) in cases {
        let limits = Limits {
            cond: Some(cond),
            ..Limits::default()
        };
        stub(face(activated(CostPart::Tap, limits)), want);
    }
}

#[test]
fn trigger_events_refuse() {
    // `ClassLevel` is built (tests/class_level_trigger.rs).
    let cases = [TriggerEvent::State(Filter::SameObject(ObjRef::Source))];
    for ev in cases {
        stub(face(triggered(ev)), "engine:trigger event not built");
    }
}

/// `Change::ProhibitGameEnd` is built (tests/game_end_prohibition.rs).
#[test]
fn static_changes_refuse() {
    stub(
        face(static_change(Change::MaxBlockers(1))),
        "engine:max blockers not built",
    );
}
