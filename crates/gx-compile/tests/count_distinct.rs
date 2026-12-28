//! `Expr::Distinct` (CR 208.1, 305.6, 205.2a, 105.2): one `COUNT_DISTINCT`
//! over the set's filter, as an amount and inside an `If` condition. Invented
//! IR only.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::compile;
use gx_compile::routine::validate::{DISTINCT_INDEX, check_routine};
use gx_ir::arith::{DistinctProp, Expr};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value};
use gx_prog::filter::values;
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
    let body = Body {
        effects,
        ..Body::default()
    };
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
        let n: Vec<_> = ops
            .iter()
            .filter(|i| i.op == Opcode::CountDistinct)
            .collect();
        assert_eq!(n.len(), 1, "{p:?}");
        assert_eq!(n[0].args[2], Arg::Imm(code), "{p:?}");
    }
}

/// "Three or more different powers" in an `If` reads the same op.
#[test]
fn an_if_condition_compiles_the_count() {
    let ops = ops_of(vec![Effect::If {
        cond: Cond::Compare(
            distinct(creatures(), DistinctProp::Powers),
            Cmp::Ge,
            Value::Fixed(3),
        ),
        then: vec![Effect::GainLife(
            PlayerSet::One(PlayerRef::You),
            Value::Fixed(1),
        )],
        otherwise: vec![],
    }])
    .expect("compiles");
    assert!(ops.iter().any(|i| i.op == Opcode::CountDistinct));
}

/// The source alone may be left out ("other" permanents): it is the op's own
/// flag (bit 7 of the index), not a loop. With any other skipped object the set is collected
/// into a register first, which the index names (bit 6, bits 8 to 10).
#[test]
fn the_source_is_left_out_by_the_ops_flag_and_another_skip_by_a_loop() {
    let others = |who| ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Not(Box::new(Filter::SameObject(who))),
        ]),
    };
    let gain = |s| {
        vec![Effect::GainLife(
            PlayerSet::One(PlayerRef::You),
            distinct(s, DistinctProp::CardTypes),
        )]
    };
    let ops = ops_of(gain(others(ObjRef::Source))).expect("compiles");
    let n: Vec<_> = ops
        .iter()
        .filter(|i| i.op == Opcode::CountDistinct)
        .collect();
    assert_eq!(n.len(), 1);
    assert_eq!(n[0].args[2], Arg::Imm(0x82));
    let ops = ops_of(gain(others(ObjRef::Target(0)))).expect("compiles");
    let at = |op| ops.iter().position(|i| i.op == op).expect("the op");
    let (add, count) = (at(Opcode::SetAdd), at(Opcode::CountDistinct));
    assert!(at(Opcode::ForEachObj) < add && add < count);
    let Arg::Imm(index) = ops[count].args[2] else {
        panic!("an index")
    };
    let asked = values::read(index).expect("an index the op reads");
    assert_eq!((asked.prop, asked.other), (values::CARD_TYPES, false));
    assert_eq!(
        asked
            .set
            .map(|r| ops[add].args[0] == Arg::Imm(u16::from(r))),
        Some(true)
    );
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
        let n = ops
            .iter()
            .find(|i| i.op == Opcode::CountDistinct)
            .expect("the op");
        assert_eq!(n.args[2], Arg::Imm(code), "{p:?}");
    }
    assert_eq!(
        ask(DistinctProp::Powers).unwrap_err(),
        "engine:largest group of this property"
    );
}

/// The program check reads every index word: an unknown property, a set register no routine has and
/// a register's number without the set flag are errors, not another count.
#[test]
fn an_index_word_the_op_cannot_read_is_refused_by_name() {
    let one = |w| {
        [
            Instr::new(Opcode::CountDistinct, Arg::Reg(0), Arg::Imm(0), Arg::Imm(w))
                .encode()
                .unwrap(),
        ]
    };
    for code in 0..=values::PLANESWALKER_TYPES {
        for w in [u16::from(code), u16::from(code | values::OTHER)] {
            assert_eq!(check_routine(&one(w), 0, &[]), Ok(()), "{w:#x}");
        }
        for reg in 0..6 {
            let w = values::over(code, reg);
            assert_eq!(
                values::read(w).map(|a| (a.prop, a.set)),
                Some((code, Some(reg)))
            );
            assert_eq!(check_routine(&one(w), 0, &[]), Ok(()), "{w:#x}");
        }
        for w in [
            values::over(code, 6),
            values::over(code, 7),
            u16::from(code) | 1 << 8,
            values::over(code, 0) | 1 << 11,
        ] {
            assert_eq!(
                check_routine(&one(w), 0, &[]),
                Err(DISTINCT_INDEX.into()),
                "{w:#x}"
            );
        }
    }
    assert_eq!(check_routine(&one(13), 0, &[]), Err(DISTINCT_INDEX.into()));
}
