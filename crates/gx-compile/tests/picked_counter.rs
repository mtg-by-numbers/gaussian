//! One counter of a kind its controller picks (`Effect::PickedCounter`, CR 122.1, 608.2d), and one
//! more of each kind there: which ops, and by which register the kind is named.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine;
use gx_ir::effect::{
    Body, Counter, CounterAct, CounterHolder, Effect, PickedCounter, Players, Target, TargetKind,
};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, Zone};
use gx_ir::value::Value;
use gx_prog::op::{Arg, CHOICE_COUNTER, COUNTER_IN, Instr, Opcode, counter_in};

fn target(kind: TargetKind) -> Target {
    Target { kind, filter: Filter::Any, players: Players::All }
}

fn ops(targets: Vec<Target>, e: Effect) -> Vec<Instr> {
    let body = Body { targets, effects: vec![e], ..Default::default() };
    let c = routine::compile(&body, &Subtypes::default()).expect("compiles");
    c.ops.iter().map(|&w| Instr::decode(w).expect("decodes")).collect()
}

fn picked(on: CounterHolder, act: CounterAct) -> Effect {
    Effect::PickedCounter(PickedCounter { on, act })
}

/// The kind is asked of the controller, on the register of the target, and the change names the
/// register of the answer.
#[test]
fn the_kind_is_picked_and_then_named_by_its_register() {
    let on = CounterHolder::Object(ObjRef::Target(0));
    for (act, op) in [
        (CounterAct::Another, Opcode::AddCounters),
        (CounterAct::Remove, Opcode::RemoveCounters),
    ] {
        let o = ops(vec![target(TargetKind::Object(Zone::Battlefield))], picked(on, act));
        assert_eq!(o[0].op, Opcode::ChooseValue);
        assert_eq!(o[0].args[..2], [Arg::Reg(1), Arg::Imm(CHOICE_COUNTER)]);
        assert_eq!(o[1].op, op);
        assert_eq!(o[1].args, [Arg::Reg(0), Arg::Imm(COUNTER_IN + 1), Arg::Imm(1)]);
    }
}

/// CR 122.5: one counter moves, and its new object is the second target.
#[test]
fn a_move_names_the_kind_in_the_low_byte() {
    let two = vec![target(TargetKind::Object(Zone::Battlefield)); 2];
    let act = CounterAct::Move(ObjRef::Target(1));
    let o = ops(two, picked(CounterHolder::Object(ObjRef::Target(0)), act));
    let word = 1 << 8 | (COUNTER_IN + 2);
    assert_eq!(o[1].op, Opcode::MoveCounters);
    assert_eq!(o[1].args, [Arg::Reg(0), Arg::Reg(1), Arg::Imm(word)]);
}

/// The source is loaded, since the choice reads a register; a player target is its own register.
#[test]
fn the_source_is_loaded_and_a_player_is_not() {
    let o = ops(vec![], picked(CounterHolder::Object(ObjRef::Source), CounterAct::Remove));
    assert_eq!([o[0].op, o[1].op], [Opcode::Load, Opcode::ChooseValue]);
    let on = CounterHolder::Player(PlayerRef::Target(0));
    let o = ops(vec![target(TargetKind::Player)], picked(on, CounterAct::Another));
    assert_eq!([o[0].op, o[1].op], [Opcode::ChooseValue, Opcode::AddCounters]);
}

/// CR 122.1: one more of each kind there is kind 0, and nobody picks.
#[test]
fn one_more_of_each_kind_asks_nothing() {
    let e = Effect::AddCounters {
        on: ObjSet::One(ObjRef::Target(0)),
        counter: Counter::EachKind,
        count: Value::Fixed(1),
    };
    let o = ops(vec![target(TargetKind::Object(Zone::Battlefield))], e);
    assert_eq!(o[0].op, Opcode::AddCounters);
    assert_eq!(o[0].args, [Arg::Reg(0), Arg::Imm(0), Arg::Imm(1)]);
}

/// No counter id is read as a register, nor is the filters' "any kind".
#[test]
fn no_counter_id_names_a_register() {
    let last = gx_ir::effect::PLAIN_COUNTERS.len();
    for i in 0..last {
        let id = gx_ir::effect::plain_counter_id(i as u8).expect("an id");
        assert_eq!(counter_in(u16::from(id)), None);
    }
    assert_eq!(counter_in(u16::from(gx_prog::filter::atom::ANY_COUNTER)), None);
    assert_eq!(counter_in(COUNTER_IN + 7), Some(7));
}
