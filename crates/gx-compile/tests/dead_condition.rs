//! A condition whose register is dead (CR 608.2b, 608.2c): a target it read
//! left, so the instruction that tests it cannot be met. `gx-compile` emits
//! `If` and the loop guards so that a dead condition skips the guarded
//! effect, never runs it.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::compile;
use gx_ir::arith::Expr;
use gx_ir::effect::{Body, Effect, Players, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value};
use gx_prog::op::disassemble;

/// The ops `body` compiles to, one to a line, without the closing `RET`.
fn ops_of(body: &Body) -> Vec<String> {
    let c = compile(body, &Subtypes::default()).expect("compiles");
    let mut text = String::new();
    disassemble(&c.ops, &mut text).expect("the ops disassemble");
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    assert_eq!(lines.pop().as_deref(), Some("RET"), "a routine ends in RET");
    // The compiled slice is padded past its `RET` with zero ops, which decode
    // as more `RET`s.
    while lines.last().map(String::as_str) == Some("RET") {
        lines.pop();
    }
    lines
}

fn assert_ops(body: &Body, expect: &str) {
    let want: Vec<&str> = expect.lines().collect();
    assert_eq!(ops_of(body), want, "{expect}");
}

/// A creature target and a player target: the creature can die while the
/// player keeps the spell from being removed with none legal (CR 608.2b).
fn targets() -> Vec<Target> {
    vec![
        Target {
            kind: TargetKind::Object(Zone::Battlefield),
            filter: Filter::Type(CardType::Creature),
            players: Players::All,
        },
        Target {
            kind: TargetKind::Player,
            filter: Filter::Any,
            players: Players::All,
        },
    ]
}

/// CR 608.2c: "if the creature's power is 1 or more, you gain 5 life" tests a
/// dead register when its target left. `JUMP_IF` onto the `then` arm with the
/// arm after a `JUMP` over it: a dead condition takes neither jump, so the
/// `then` arm does not run.
#[test]
fn an_if_jumps_over_its_then_arm_so_a_dead_condition_skips_it() {
    let body = Body {
        targets: targets(),
        effects: vec![Effect::If {
            cond: Cond::Compare(
                Value::Expr(Box::new(Expr::Of(Prop::Power, ObjRef::Target(0)))),
                Cmp::Ge,
                Value::Fixed(1),
            ),
            then: vec![Effect::GainLife(
                PlayerSet::One(PlayerRef::You),
                Value::Fixed(5),
            )],
            otherwise: Vec::new(),
        }],
        ..Default::default()
    };
    let power = gx_prog::filter::prop::POWER;
    assert_ops(
        &body,
        &format!(
            "GET r2, r0, #{power}\nLE r2, #1, r2\nJUMP_IF r2, #4\nJUMP #5\nGAIN_LIFE ctx.controller, #5"
        ),
    );
}

/// CR 608.2b: "destroy each creature with power less than target creature's
/// power" with the target gone. The comparison's right-hand side is dead, so
/// the guard takes neither jump and the `JUMP` past the body skips every
/// member: the loop does nothing rather than destroying each creature.
#[test]
fn a_dead_loop_guard_skips_the_body_instead_of_running_it() {
    let set = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Permanent,
            Filter::Type(CardType::Creature),
            Filter::Compare(
                Prop::Power,
                Cmp::Lt,
                Value::Expr(Box::new(Expr::Of(Prop::Power, ObjRef::Target(0)))),
            ),
        ]),
    };
    let body = Body {
        targets: targets(),
        effects: vec![Effect::Destroy(set)],
        ..Default::default()
    };
    let power = gx_prog::filter::prop::POWER;
    assert_ops(
        &body,
        &format!(
            "GET r2, r0, #{power}\nBATCH_OPEN\nFOR_EACH_OBJ r3, #0, #9\nGET r4, r3, #{power}\nLT r5, r4, r2\nJUMP_IF r5, #7\nJUMP #8\nDESTROY r3\nNEXT #2\nBATCH_CLOSE"
        ),
    );
}
