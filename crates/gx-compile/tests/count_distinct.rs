//! `Expr::Distinct` (CR 208.1, 305.6, 205.2a, 105.2): one `COUNT_DISTINCT`
//! over the set's filter, as an amount and inside an `If` condition. Invented
//! IR only.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::compile;
use gx_ir::arith::{DistinctProp, Expr};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value};
use gx_prog::op::{Arg, Instr, Opcode};

fn creatures() -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::Type(CardType::Creature),
    }
}

fn distinct(s: ObjSet, p: DistinctProp) -> Value {
    Value::Expr(Box::new(Expr::Distinct(s, p)))
}

fn ops_of(effects: Vec<Effect>) -> Result<Vec<Instr>, String> {
    let body = Body { effects, ..Body::default() };
    compile(&body, &Subtypes::default())
        .map(|c| c.ops.iter().map(|&o| Instr::decode(o).unwrap()).collect())
}

/// Each property is its own index operand of one `COUNT_DISTINCT`.
#[test]
fn each_property_is_one_count_distinct() {
    for (p, code) in [
        (DistinctProp::Powers, 0),
        (DistinctProp::BasicLandTypes, 1),
        (DistinctProp::CardTypes, 2),
        (DistinctProp::Colours, 3),
        (DistinctProp::Names, 4),
        (DistinctProp::ManaValues, 5),
        (DistinctProp::CreatureTypes, 6),
    ] {
        let ops = ops_of(vec![Effect::GainLife(
            PlayerSet::One(PlayerRef::You),
            distinct(creatures(), p),
        )])
        .expect("compiles");
        let n: Vec<_> = ops.iter().filter(|i| i.op == Opcode::CountDistinct).collect();
        assert_eq!(n.len(), 1, "{p:?}");
        assert_eq!(n[0].args[2], Arg::Imm(code), "{p:?}");
    }
}

/// "Three or more different powers" in an `If` reads the same op.
#[test]
fn an_if_condition_compiles_the_count() {
    let ops = ops_of(vec![Effect::If {
        cond: Cond::Compare(distinct(creatures(), DistinctProp::Powers), Cmp::Ge, Value::Fixed(3)),
        then: vec![Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Fixed(1))],
        otherwise: vec![],
    }])
    .expect("compiles");
    assert!(ops.iter().any(|i| i.op == Opcode::CountDistinct));
}

/// The source alone may be left out ("other" permanents): it is the op's own
/// flag (bit 7 of the index), not a loop. Any other skipped object is refused,
/// not miscounted.
#[test]
fn the_source_is_left_out_by_the_ops_flag_and_another_skip_is_refused() {
    let others = |who| ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Not(Box::new(Filter::SameObject(who))),
        ]),
    };
    let gain = |s| vec![Effect::GainLife(PlayerSet::One(PlayerRef::You), distinct(s, DistinctProp::CardTypes))];
    let ops = ops_of(gain(others(ObjRef::Source))).expect("compiles");
    let n: Vec<_> = ops.iter().filter(|i| i.op == Opcode::CountDistinct).collect();
    assert_eq!(n.len(), 1);
    assert_eq!(n[0].args[2], Arg::Imm(0x82));
    assert_eq!(ops_of(gain(others(ObjRef::Target(0)))).unwrap_err(), "compile:distinct set");
}

/// The largest group is the same op with a code of its own (CR 201.2, 205.3m); no other
/// property has one.
#[test]
fn the_largest_group_is_one_count_distinct() {
    let ask = |p| {
        ops_of(vec![Effect::GainLife(
            PlayerSet::One(PlayerRef::You),
            Value::Expr(Box::new(Expr::LargestGroup(creatures(), p))),
        )])
    };
    for (p, code) in [(DistinctProp::Names, 7), (DistinctProp::CreatureTypes, 8)] {
        let ops = ask(p).expect("compiles");
        let n = ops.iter().find(|i| i.op == Opcode::CountDistinct).expect("the op");
        assert_eq!(n.args[2], Arg::Imm(code), "{p:?}");
    }
    assert_eq!(ask(DistinctProp::Powers).unwrap_err(), "engine:largest group of this property");
}
