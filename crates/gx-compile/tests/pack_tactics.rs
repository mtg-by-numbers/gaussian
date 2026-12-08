//! An attack trigger with an event-time total-power intervening "if"
//! (`Cond::OnEvent(Compare(Sum(Power, attacking creatures you control), Ge,
//! Fixed(6)))`, CR 603.4, 508.1, 508.4) compiles to a trigger row carrying
//! `cond::SUM_POWER_AT_LEAST`, `cmp::GE`, `6` and no resolution re-test in its
//! routine. Dropping `OnEvent` (the wrong-compile mutant) re-introduces the
//! leading `JUMP_IF ...; RET` resolution check.
//!
//! Invented IR only: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::arith::Expr;
use gx_ir::card::Card;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value};
use gx_prog::filter::cmp;
use gx_prog::op::{Instr, Opcode};
use gx_prog::spell::cond;

fn attacking_creatures_you_control() -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Permanent,
            Filter::Type(CardType::Creature),
            Filter::Attacking,
            Filter::Controller(Relation::You),
        ]),
    }
}

fn compile_trigger(lead: Cond) -> layout::TriggerRow {
    let card = Card {
        types: vec![CardType::Creature],
        pt: Some((0, 1)),
        abilities: vec![Ability::Triggered {
            event: TriggerEvent::Attacks(Filter::SameObject(ObjRef::Source)),
            body: Body {
                targets: Vec::new(),
                effects: vec![
                    Effect::Intervening(lead),
                    Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Fixed(1)),
                ],
                ..Default::default()
            },
        }],
        ..Card::default()
    };
    let compiled = layout::compile(&card, &Subtypes::default()).expect("compiles");
    compiled.triggers.into_iter().next().expect("one trigger")
}

fn opcodes(row: &layout::TriggerRow) -> Vec<Opcode> {
    row.ops
        .iter()
        .filter_map(|&op| Instr::decode(op).ok().map(|i| i.op))
        .collect()
}

#[test]
fn event_time_attacking_power_compiles_without_resolution_retest() {
    let sum = Cond::Compare(
        Value::Expr(Box::new(Expr::Sum(
            Prop::Power,
            attacking_creatures_you_control(),
        ))),
        Cmp::Ge,
        Value::Fixed(6),
    );
    let row = compile_trigger(Cond::OnEvent(Box::new(sum)));
    assert_eq!(
        (row.cond.kind, row.cond.cmp, row.cond.value),
        (cond::SUM_POWER_AT_LEAST, cmp::GE, 6)
    );
    let ops = opcodes(&row);
    assert!(
        !ops.windows(2).any(|w| w == [Opcode::JumpIf, Opcode::Ret]),
        "event-time condition must not emit a resolution re-test: {ops:?}"
    );
}

#[test]
fn unwrapped_attacking_power_emits_resolution_retest() {
    let sum = Cond::Compare(
        Value::Expr(Box::new(Expr::Sum(
            Prop::Power,
            attacking_creatures_you_control(),
        ))),
        Cmp::Ge,
        Value::Fixed(6),
    );
    let row = compile_trigger(sum);
    assert_eq!(
        (row.cond.kind, row.cond.cmp, row.cond.value),
        (cond::SUM_POWER_AT_LEAST, cmp::GE, 6)
    );
    let ops = opcodes(&row);
    assert!(
        ops.windows(2).any(|w| w == [Opcode::JumpIf, Opcode::Ret]),
        "unwrapped condition should emit a resolution re-test: {ops:?}"
    );
}
