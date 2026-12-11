//! Player poison counters (CR 122.1f, 122.6, 704.5c): `Effect::PutPlayerCounters`,
//! `Expr::PlayerCounters`, `Cond::OpponentCounters` (routines + conditional casting
//! costs), and `StaticCond::OpponentCountersAtLeast`. Invented IR only.

gx_alloc::install!();

use gx_compile::casting::{self, Rows as CastRows};
use gx_compile::filter::Subtypes;
use gx_compile::routine::counter as ids;
use gx_compile::routine::{compile, compile_trigger};
use gx_compile::statics::{cond as scond, row as static_row};
use gx_ir::arith::Expr;
use gx_ir::casting::Casting;
use gx_ir::change::{Amount, Change};
use gx_ir::effect::{Body, Counter, Effect, Players, Target, TargetKind};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::flow::Cond;
use gx_ir::statics::{Scope, StaticAbility, StaticCond};
use gx_ir::value::{Cmp, Value};
use gx_prog::casting::flag as cflag;
use gx_prog::op::{Arg, Instr, Opcode};
use gx_prog::spell::tally;

fn decode(ops: &[gx_prog::op::d02_ir_program_filters::Op]) -> Vec<Instr> {
    ops.iter().map(|&o| Instr::decode(o).unwrap()).collect()
}

fn body_of(effects: Vec<Effect>) -> Body {
    Body { effects, ..Body::default() }
}

fn put(players: PlayerSet, counter: Counter, count: i32) -> Effect {
    Effect::PutPlayerCounters { players, counter, count: Value::Fixed(count) }
}

/// CR 122.1f, 122.6: opponents batch, LKI controller after destroy, event subject, and kind refusals.
#[test]
fn put_player_poison_shapes_and_kind_refusals() {
    let st = Subtypes::default();
    let opps = decode(&compile(&body_of(vec![put(PlayerSet::Opponents(PlayerRef::You), Counter::Poison, 1)]), &st).unwrap().ops);
    assert!(opps.iter().any(|i| i.op == Opcode::BatchOpen));
    assert!(opps.iter().any(|i| i.op == Opcode::ForEachSeat));
    let add = opps.iter().find(|i| i.op == Opcode::AddCounters).unwrap();
    assert_eq!((add.args[1], add.args[2]), (Arg::Imm(u16::from(ids::SEAT_POISON)), Arg::Imm(1)));
    assert!(opps.iter().any(|i| i.op == Opcode::BatchClose));

    // Destroyed target's controller uses pre-move LKI copy (CR 608.2h).
    let lki_body = Body {
        targets: vec![Target { kind: TargetKind::Object(Zone::Battlefield), filter: Filter::Any, players: Players::All }],
        effects: vec![
            Effect::Destroy(ObjSet::One(ObjRef::Target(0))),
            put(PlayerSet::One(PlayerRef::ControllerOf(ObjRef::Target(0))), Counter::Poison, 1),
        ],
        ..Body::default()
    };
    let lki = decode(&compile(&lki_body, &st).unwrap().ops);
    assert_eq!(lki[0].op, Opcode::Load);
    assert!(lki.iter().any(|i| i.op == Opcode::AddCounters && i.args[1] == Arg::Imm(u16::from(ids::SEAT_POISON))));

    // Damage trigger event subject marks `reads_event_subject` (CR 603.2).
    let trig = compile_trigger(&body_of(vec![put(PlayerSet::One(PlayerRef::EventSubject), Counter::Poison, 1)]), &st, Zone::Graveyard).unwrap();
    assert!(trig.reads_event_subject);
    assert!(decode(&trig.ops).iter().any(|i| i.op == Opcode::AddCounters && i.args[1] == Arg::Imm(u16::from(ids::SEAT_POISON))));

    // Poison refuses on objects; object counters refuse on players.
    assert!(compile(&body_of(vec![Effect::AddCounters { on: ObjSet::One(ObjRef::Source), counter: Counter::Poison, count: Value::Fixed(1) }]), &st).is_err());
    assert!(compile(&body_of(vec![put(PlayerSet::One(PlayerRef::You), Counter::PlusOne, 1)]), &st).is_err());
}

/// CR 122.1f, 608.2c: `Expr::PlayerCounters` (one player and opponents sum) and `Cond::OpponentCounters`.
#[test]
fn player_counters_reads_and_corrupted_routine_cond() {
    let st = Subtypes::default();
    let gain = |p| body_of(vec![Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Expr(Box::new(Expr::PlayerCounters(Counter::Poison, p))))]);
    let one = decode(&compile(&gain(PlayerSet::One(PlayerRef::You)), &st).unwrap().ops);
    assert!(one.iter().any(|i| i.op == Opcode::CountCounters && i.args[2] == Arg::Imm(u16::from(ids::SEAT_POISON))));

    let opps = decode(&compile(&gain(PlayerSet::Opponents(PlayerRef::You)), &st).unwrap().ops);
    assert!(opps.iter().any(|i| i.op == Opcode::ForEachSeat));
    assert!(opps.iter().any(|i| i.op == Opcode::CountCounters && i.args[2] == Arg::Imm(u16::from(ids::SEAT_POISON))));

    let corrupted = body_of(vec![Effect::If {
        cond: Cond::Not(Box::new(Cond::OpponentCounters(Counter::Poison, Cmp::Ge, Value::Fixed(3)))),
        then: vec![Effect::LoseLife(PlayerSet::One(PlayerRef::You), Value::Fixed(2))],
        otherwise: vec![],
    }]);
    let ops = decode(&compile(&corrupted, &st).unwrap().ops);
    assert!(ops.iter().any(|i| i.op == Opcode::ForEachSeat));
    assert!(ops.iter().any(|i| i.op == Opcode::CountCounters && i.args[2] == Arg::Imm(u16::from(ids::SEAT_POISON))));
    assert!(ops.iter().any(|i| i.op == Opcode::Max));
}

/// CR 122.1f, 611.3a, 601.2f, 118.7: Corrupted static condition and conditional casting reduction.
#[test]
fn corrupted_static_and_casting_reduction_compile() {
    let st = Subtypes::default();
    let s = StaticAbility {
        scope: Scope::This,
        changes: vec![Change::Pump { power: Amount::Fixed(1), toughness: Amount::Fixed(1) }],
        cond: Some(StaticCond::OpponentCountersAtLeast(Counter::Poison, 3)),
    };
    let r = static_row(&s, &st, &mut Vec::new()).unwrap();
    assert_eq!((r.cond, r.arg), (scond::OPPONENT_SEAT_COUNTERS, (u16::from(ids::SEAT_POISON), 3)));

    let mut rows = CastRows::default();
    let rule = Casting::If(
        Box::new(Cond::OpponentCounters(Counter::Poison, Cmp::Ge, Value::Fixed(3))),
        Box::new(Casting::ReduceSelf(vec![(None, 2)])),
    );
    casting::row(&rule, &st, &mut rows).unwrap();
    let rec = rows.records[0];
    assert_eq!(rec.flags, cflag::REDUCE | cflag::AT_LEAST | cflag::SEAT_COUNTER);
    assert_eq!(rec.subtype, u16::from(ids::SEAT_POISON) | tally::ANY_OPPONENT);
    assert_eq!((rec.at_least, rec.pips[gx_prog::spell::GENERIC]), (3, 2));
}
