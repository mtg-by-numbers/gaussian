//! Routine compilation for `Expr::Of` (CR 608.2h, 208.1, 202.3):
//! one object's power, toughness or mana value. A target read goes through
//! the copy register the routine takes at pc 0, so a read after the target
//! moved is its last known information.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{assemble_text, compile};
use gx_ir::arith::Expr;
use gx_ir::effect::{Body, Counter, Destination, Effect, Players, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Zone};
use gx_ir::value::Value;

fn target_creature() -> Target {
    Target {
        kind: TargetKind::Object(Zone::Battlefield),
        filter: Filter::Type(CardType::Creature),
        players: Players::All,
    }
}

/// (a) CR 608.2h: exiling a target creature then gaining life equal to its
/// power takes the copy before `EXILE` and reads the copy afterwards.
#[test]
fn moved_target_reads_the_copy_after_exile() {
    let b = Body {
        targets: vec![target_creature()],
        effects: vec![
            Effect::Move(ObjSet::One(ObjRef::Target(0)), Destination::Exile),
            Effect::GainLife(
                PlayerSet::One(PlayerRef::ControllerOf(ObjRef::Target(0))),
                Value::Expr(Box::new(Expr::Of(Prop::Power, ObjRef::Target(0)))),
            ),
        ],
        ..Default::default()
    };
    let c = compile(&b, &Subtypes::default()).expect("compiles");
    let want = assemble_text(
        "LOAD r1, r0\nEXILE r0\nGET r2, r1, #1\nGET r3, r1, #4\nGAIN_LIFE r3, r2\nRET",
    )
    .expect("expected ops assemble");
    assert_eq!(format!("{:?}", c.ops), format!("{want:?}"));
}

/// (b) CR 608.2h, 208.1: a target creature the routine never moves keeps its
/// followed register and reads `GET` in place before `ADD_COUNTERS`.
#[test]
fn unmoved_target_reads_in_place() {
    let b = Body {
        targets: vec![target_creature()],
        effects: vec![Effect::AddCounters {
            on: ObjSet::One(ObjRef::Target(0)),
            counter: Counter::PlusOne,
            count: Value::Expr(Box::new(Expr::Of(Prop::Power, ObjRef::Target(0)))),
        }],
        ..Default::default()
    };
    let c = compile(&b, &Subtypes::default()).expect("compiles");
    let want = assemble_text("GET r1, r0, #1\nADD_COUNTERS r0, #1, r1\nRET")
        .expect("expected ops assemble");
    assert_eq!(format!("{:?}", c.ops), format!("{want:?}"));
}

/// (c) CR 608.2h, 113.7a: `Of(_, Source)` reads `GET .., ctx.self, ..`,
/// and `AttachedToSource` refuses.
#[test]
fn source_reads_ctx_self_and_attached_refuses() {
    let b = Body {
        targets: Vec::new(),
        effects: vec![Effect::GainLife(
            PlayerSet::One(PlayerRef::You),
            Value::Expr(Box::new(Expr::Of(Prop::Power, ObjRef::Source))),
        )],
        ..Default::default()
    };
    let c = compile(&b, &Subtypes::default()).expect("compiles");
    let want = assemble_text("GET r0, ctx.self, #1\nGAIN_LIFE ctx.controller, r0\nRET")
        .expect("expected ops assemble");
    assert_eq!(format!("{:?}", c.ops), format!("{want:?}"));

    let bad = Body {
        targets: Vec::new(),
        effects: vec![Effect::GainLife(
            PlayerSet::One(PlayerRef::You),
            Value::Expr(Box::new(Expr::Of(
                Prop::Toughness,
                ObjRef::AttachedToSource,
            ))),
        )],
        ..Default::default()
    };
    assert_eq!(
        compile(&bad, &Subtypes::default()).err().as_deref(),
        Some("compile:object property attached")
    );
}

/// (d) A body that reads no target information compiles to the exact ops it
/// compiled to on origin/main (no copy, no snapshot around `EXILE`).
#[test]
fn body_without_info_read_is_unchanged() {
    let b = Body {
        targets: vec![target_creature()],
        effects: vec![
            Effect::Move(ObjSet::One(ObjRef::Target(0)), Destination::Exile),
            Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Fixed(3)),
        ],
        ..Default::default()
    };
    let c = compile(&b, &Subtypes::default()).expect("compiles");
    let want = assemble_text("EXILE r0\nGAIN_LIFE ctx.controller, #3\nRET")
        .expect("expected ops assemble");
    assert_eq!(format!("{:?}", c.ops), format!("{want:?}"));
}
