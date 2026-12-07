//! An `Effect::DamageExcess` compiles to one `DEAL_DAMAGE_EXCESS` whose source
//! and recipient operands are the two target registers, not `ctx.self`
//! (CR 120.2, 120.4a).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::compile;
use gx_ir::effect::{Body, Effect, Players, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, Zone};
use gx_ir::value::Value;
use gx_prog::op::{Arg, Ctx, Instr, Opcode};

fn targets() -> Vec<Target> {
    vec![
        Target {
            kind: TargetKind::Object(Zone::Battlefield),
            filter: Filter::Type(CardType::Creature),
            players: Players::All,
        },
        Target {
            kind: TargetKind::Any,
            filter: Filter::Any,
            players: Players::All,
        },
    ]
}

#[test]
fn a_target_source_compiles_with_the_two_target_registers() {
    let body = Body {
        targets: targets(),
        effects: vec![Effect::DamageExcess {
            source: ObjRef::Target(0),
            to: ObjRef::Target(1),
            amount: Value::Fixed(6),
        }],
        ..Default::default()
    };
    let compiled = compile(&body, &Subtypes::default()).expect("the body compiles");
    let ops: Vec<_> = compiled
        .ops
        .iter()
        .filter_map(|o| Instr::decode(*o).ok())
        .collect();
    let excess: Vec<_> = ops
        .iter()
        .filter(|i| i.op == Opcode::DealDamageExcess)
        .collect();
    assert_eq!(excess.len(), 1, "one DEAL_DAMAGE_EXCESS op: {ops:?}");
    assert_eq!(excess[0].args[0], Arg::Reg(0), "{:?}", excess[0]);
    assert_eq!(excess[0].args[1], Arg::Reg(1), "{:?}", excess[0]);
}

#[test]
fn a_source_source_compiles_against_ctx_self() {
    let body = Body {
        targets: targets(),
        effects: vec![Effect::DamageExcess {
            source: ObjRef::Source,
            to: ObjRef::Target(1),
            amount: Value::Fixed(6),
        }],
        ..Default::default()
    };
    let compiled = compile(&body, &Subtypes::default()).expect("the body compiles");
    let excess: Vec<_> = compiled
        .ops
        .iter()
        .filter_map(|o| Instr::decode(*o).ok())
        .filter(|i| i.op == Opcode::DealDamageExcess)
        .collect();
    assert_eq!(excess.len(), 1);
    assert_eq!(excess[0].args[0], Arg::Ctx(Ctx::Source), "{:?}", excess[0]);
}

#[test]
fn a_recipient_that_is_not_a_target_is_refused() {
    let body = Body {
        targets: targets(),
        effects: vec![Effect::DamageExcess {
            source: ObjRef::Target(0),
            to: ObjRef::Source,
            amount: Value::Fixed(6),
        }],
        ..Default::default()
    };
    assert_eq!(
        compile(&body, &Subtypes::default()).unwrap_err(),
        "compile:damage excess"
    );
}

#[test]
fn a_player_target_source_is_refused() {
    let mut targets = targets();
    targets[0].kind = TargetKind::Player;
    let body = Body {
        targets,
        effects: vec![Effect::DamageExcess {
            source: ObjRef::Target(0),
            to: ObjRef::Target(1),
            amount: Value::Fixed(6),
        }],
        ..Default::default()
    };
    assert_eq!(
        compile(&body, &Subtypes::default()).unwrap_err(),
        "compile:damage source"
    );
}
