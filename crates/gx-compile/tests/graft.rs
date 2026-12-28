//! Compilation of `Effect::MoveCounters` (CR 122.5) and Graft (CR 702.58).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_compile::routine;
use gx_front::lower::index::Index;
use gx_front::ogram::{self, Release};
use gx_ir::effect::{Body, Counter, Effect, Target, TargetKind};
use gx_ir::filter::{Filter, ObjRef, Zone};
use gx_ir::value::Value;
use gx_prog::op::{Arg, Instr, Opcode};
use gx_prog::spell::{Cond, On, this};

const GRAFT_ONE: &str = "c7c37369-47f8-4027-a016-a2055307dd24";
const GRAFT_TWO: &str = "cea79fa0-2a76-41f3-846f-4d1a6ff5f629";
const GRAFT_LAND: &str = "92acb789-0e42-465c-ac16-40fefec48805";

#[test]
fn move_counters_effect_compiles_and_refuses_bad_shapes() {
    let st = Subtypes::default();
    let targets = vec![Target {
        kind: TargetKind::Object(Zone::Battlefield),
        filter: Filter::Any,
        players: Default::default(),
    }];
    let body = |to, count| Body {
        targets: targets.clone(),
        effects: vec![Effect::MoveCounters {
            from: ObjRef::Source,
            to,
            counter: Counter::PlusOne,
            count,
        }],
        ..Default::default()
    };
    let all = routine::compile(&body(ObjRef::Target(0), None), &st).expect("all");
    let instr = Instr::decode(all.ops[0]).expect("decodes");
    assert_eq!(
        (instr.op, instr.args[2]),
        (Opcode::MoveCounters, Arg::Imm(1))
    );

    let one = routine::compile(&body(ObjRef::Target(0), Some(Value::Fixed(1))), &st).expect("one");
    let instr = Instr::decode(one.ops[0]).expect("decodes");
    assert_eq!(
        (instr.op, instr.args[2]),
        (Opcode::MoveCounters, Arg::Imm((1 << 8) | 1))
    );

    // CR 107.3a, 122.5: X is worked out into a register, and the word names that register.
    let x = routine::compile(&body(ObjRef::Target(0), Some(Value::X)), &st).expect("X");
    let (load, moves) = (Instr::decode(x.ops[0]), Instr::decode(x.ops[1]));
    let (load, moves) = (load.expect("decodes"), moves.expect("decodes"));
    let Arg::Reg(r) = load.args[0] else {
        panic!("X in a register: {load:?}")
    };
    let word = ((gx_prog::op::COUNT_IN + u16::from(r)) << 8) | 1;
    assert_eq!(
        (load.op, moves.op, moves.args[2]),
        (Opcode::Load, Opcode::MoveCounters, Arg::Imm(word))
    );
    let most = Value::Fixed(i32::from(gx_prog::op::COUNT_IN));
    assert_eq!(
        routine::compile(&body(ObjRef::Target(0), Some(most)), &st).unwrap_err(),
        "engine:move counters count"
    );
    assert_eq!(
        routine::compile(&body(ObjRef::EventSubject, Some(Value::Fixed(1))), &st).unwrap_err(),
        "engine:event subject outside a trigger"
    );
}

#[test]
fn real_graft_faces_compile() {
    let Some(dir) = ogram::default_dir() else {
        println!("graft: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("pinned release opens");
    let ix = Index::open(&rel).expect("lowered index opens");
    let st = Subtypes::default();

    for (oid, want_n) in [(GRAFT_ONE, 1), (GRAFT_TWO, 2), (GRAFT_LAND, 1)] {
        let lowered = ix.lower_one(oid).unwrap().expect("graft face lowers");
        let row = compile(&lowered.card, &st).expect("graft face compiles");
        assert_eq!(row.enter.counters[0], (1, want_n, false), "{oid}");
        assert_eq!(row.triggers.len(), 1, "{oid}");
        let tr = &row.triggers[0];
        assert_eq!(tr.on, On::Enter);
        assert_ne!(tr.this & this::OTHER, 0, "{oid}");
        assert_ne!(tr.this & this::GROUP, 0, "{oid}");
        assert_eq!(tr.this & this::BATCH, 0, "{oid}");
        assert_ne!(tr.cond, Cond::NONE, "{oid}");
        let ops: Vec<Opcode> = tr
            .ops
            .iter()
            .filter_map(|&op| Instr::decode(op).ok().map(|i| i.op))
            .collect();
        assert!(ops.contains(&Opcode::MoveCounters) && ops.contains(&Opcode::ChooseMay));
    }
}
