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

/// CR 122.1, 122.5: how many of each kind is asked for with the bound every such question has, "up to" is one
/// number for all kinds, and the number names the register it was picked into.
#[test]
fn as_many_as_picked_of_each_kind() {
    use gx_ir::effect::PickedCounters;
    use gx_prog::op::{ANY_MOST, CHOICE_NEXT_COUNTER, CHOICE_NUMBER, COUNT_IN};
    let on = |i| ObjSet::One(ObjRef::Target(i));
    let two = vec![target(TargetKind::Object(Zone::Battlefield)); 2];
    let e = |from, to, kind, most| Effect::PickedCounters(Box::new(PickedCounters { from, to, kind, most }));
    let plus = Some(Counter::PlusOne);
    for (to, named, most) in [(Some(on(1)), plus, None), (None, None, Some(Value::Fixed(3)))] {
        let o = ops(two.clone(), e(on(0), to.clone(), named, most.clone()));
        let choice = |n: u16| o.iter().find(|i| i.op == Opcode::ChooseValue && i.args[1] == Arg::Imm(n));
        let nth = |i: &Instr, k: usize| match i.args[k] {
            Arg::Reg(r) => u16::from(r),
            a => panic!("{a:?}"),
        };
        let next = (0..8).find_map(|r| choice(CHOICE_NEXT_COUNTER + r));
        assert_eq!(next.is_some(), named.is_none(), "the kinds are gone over");
        let n = nth(choice(CHOICE_NUMBER).expect("a number is asked for"), 0);
        let act = o.iter().find(|i| matches!(i.op, Opcode::MoveCounters | Opcode::RemoveCounters));
        let args = act.expect("they go").args;
        let one = |a: Arg| if let Arg::Imm(n) = a { n & 0xFF } else { panic!("{a:?}") };
        let kind = next.map_or_else(|| one(args[2]), |k| COUNTER_IN + nth(k, 0));
        assert_eq!(counter_in(kind).is_some(), named.is_none());
        let mins = o.iter().filter(|i| i.op == Opcode::Min);
        assert!(mins.clone().any(|i| i.args[2] == Arg::Imm(u16::from(ANY_MOST))));
        assert_eq!(mins.count(), 1 + usize::from(most.is_some()));
        let word = (COUNT_IN + n) << 8 | kind;
        match to {
            Some(_) => assert_eq!(args[2], Arg::Imm(word)),
            None => assert_eq!(args[1..], [Arg::Imm(kind), Arg::Reg(n as u8)]),
        }
    }
}

/// CR 608.2f: a move from several objects, or onto several, is one batch after the last question; one of several
/// kinds is refused.
#[test]
fn a_move_of_several_is_one_event() {
    use gx_ir::effect::PickedCounters;
    let on = |i| ObjSet::One(ObjRef::Target(i));
    let all = ObjSet::Zone { zone: Zone::Battlefield, players: None, filter: Filter::Any };
    let plus = Some(Counter::PlusOne);
    for (from, to, kind) in [(on(0), all.clone(), None), (all.clone(), on(0), plus), (on(0), all, plus)] {
        let e = Effect::PickedCounters(Box::new(PickedCounters { from, to: Some(to), kind, most: None }));
        let one = vec![target(TargetKind::Object(Zone::Battlefield))];
        let body = Body { targets: one, effects: vec![e], ..Default::default() };
        let r = routine::compile(&body, &Subtypes::default());
        if kind.is_none() {
            assert_eq!(r.err().as_deref(), Some("engine:counters moved in one event"));
            continue;
        }
        let o: Vec<Opcode> = (r.expect("compiles").ops.iter())
            .map(|&w| Instr::decode(w).expect("decodes").op)
            .collect();
        let at = |op| o.iter().rposition(|x| *x == op).expect("there");
        let open = at(Opcode::BatchOpen);
        assert!(at(Opcode::ChooseValue) < open && open < at(Opcode::MoveCounters));
        assert!(at(Opcode::MoveCounters) < at(Opcode::BatchClose));
    }
}

/// No counter id is read as a register, nor is the filters' "any kind".
#[test]
fn no_counter_id_names_a_register() {
    let last = gx_ir::effect::PLAIN_COUNTERS.len();
    for i in 0..last {
        let id = gx_ir::effect::plain_counter_id(i as u8).expect("an id");
        assert_eq!(counter_in(u16::from(id)), None);
    }
    for id in gx_ir::effect::RARE_PLACES {
        assert_eq!(counter_in(u16::from(id)), None);
        assert!((0..last).all(|i| gx_ir::effect::plain_counter_id(i as u8) != Some(id)));
    }
    assert_eq!(counter_in(u16::from(gx_prog::filter::atom::ANY_COUNTER)), None);
    assert_eq!(counter_in(COUNTER_IN + 7), Some(7));
}
