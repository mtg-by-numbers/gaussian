//! Seam M1-IR2: the appended IR variants of the queued M1 briefs are reachable
//! and refused by name, so the lane that builds each one starts from a
//! red-first proof that the variant is wired to its own refusal arm.
//!
//! Routine-level variants compile a hand-built body; face-level variants
//! (cost parts, the activation condition, trigger events, a casting rule and
//! static changes) compile a hand-built card through `layout::compile`.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::routine::compile;
use gx_ir::ability::{Ability, ActCond, Limits, TriggerEvent};
use gx_ir::arith::Expr;
use gx_ir::card::Card;
use gx_ir::casting::Casting;
use gx_ir::change::Change;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, Destination, Effect, Mana, Recipient};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Zone};
use gx_ir::flow::{Cond, Measure};
use gx_ir::statics::{Scope, StaticAbility};
use gx_ir::tokens::{CreateTokens, TokenFace};
use gx_ir::value::{Cmp, Value};

/// The refusal compiling `effect` alone produces.
fn refusal(effect: Effect) -> String {
    let body = Body {
        targets: Vec::new(),
        effects: vec![effect],
    };
    compile(&body, &Subtypes::default()).expect_err("the seam's arm refuses")
}

/// The refusal compiling a card with `ability` alone produces.
fn face(ability: Ability) -> String {
    let card = Card {
        types: vec![CardType::Artifact],
        abilities: vec![ability],
        ..Card::default()
    };
    layout::compile(&card, &Subtypes::default()).expect_err("the seam's arm refuses")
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
    assert_eq!(
        refusal(Effect::CreateTokensTapped(Box::new(tokens))),
        "engine:create tokens tapped not built"
    );
    assert_eq!(
        refusal(Effect::ReturnAfter {
            objects: ObjSet::Moved(0),
            until: ObjRef::Source,
        }),
        "engine:return after not built"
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
        assert_eq!(refusal(gain(v)), want);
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
        assert_eq!(refusal(when(c)), "engine:condition not built");
    }
}

#[test]
fn objects_after_a_move_refuse() {
    for o in [
        ObjRef::TargetBecame(0),
        ObjRef::SourceBecame,
        ObjRef::EventDestination,
    ] {
        assert_eq!(
            refusal(Effect::Damage {
                to: Recipient::Objects(ObjSet::One(o)),
                amount: Value::Fixed(1),
            }),
            "engine:object after a move not built"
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
    assert_eq!(
        refusal(Effect::Destroy(battlefield(counters))),
        "engine:counter filter not built"
    );
    assert_eq!(
        refusal(Effect::Destroy(battlefield(
            Filter::DealtDamageToControllerBySource
        ))),
        "engine:damage history filter not built"
    );
}

#[test]
fn moved_set_refuses() {
    let got = refusal(Effect::GainLife(
        PlayerSet::One(PlayerRef::You),
        Value::Count(Box::new(ObjSet::Moved(0))),
    ));
    assert_eq!(got, "engine:moved this way not built");
}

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
            CostPart::Move {
                set: battlefield(artifact.clone()),
                count: 1,
                to: Destination::Hand,
            },
            "engine:cost move not built",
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
        assert_eq!(face(activated(part, Limits::default())), want);
    }
}

#[test]
fn activation_conditions_refuse() {
    let cases = [
        ActCond::Controls {
            n: 1,
            filter: Filter::Type(CardType::Creature),
        },
        ActCond::SharedName {
            n: 3,
            filter: Filter::Type(CardType::Land),
        },
        ActCond::LifeAtLeastAboveStart(7),
    ];
    for cond in cases {
        let limits = Limits {
            cond: Some(cond),
            ..Limits::default()
        };
        assert_eq!(
            face(activated(CostPart::Tap, limits)),
            "engine:activation condition not built"
        );
    }
}

#[test]
fn trigger_events_refuse() {
    let cases = [
        TriggerEvent::TappedForMana {
            by: PlayerSet::One(PlayerRef::You),
            objects: Filter::Any,
            produced: Mana::C,
        },
        TriggerEvent::State(Filter::SameObject(ObjRef::Source)),
        TriggerEvent::ClassLevel {
            level: 2,
            objects: Filter::SameObject(ObjRef::Source),
        },
    ];
    for ev in cases {
        assert_eq!(face(triggered(ev)), "engine:trigger event not built");
    }
}

#[test]
fn casting_rule_refuses() {
    assert_eq!(
        face(Ability::Casting(Box::new(Casting::OnlyAfterTurn(4)))),
        "engine:cast turn bound not built"
    );
}

#[test]
fn static_changes_refuse() {
    assert_eq!(
        face(static_change(Change::ProhibitGameEnd { win: false })),
        "engine:prohibit game end not built"
    );
    assert_eq!(
        face(static_change(Change::MaxBlockers(1))),
        "engine:max blockers not built"
    );
}
