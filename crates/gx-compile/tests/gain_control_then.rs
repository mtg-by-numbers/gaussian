//! Compilation of `Effect::GainControlThen` (CR 613.1b, 611.2a, 608.2b, 608.2c,
//! 609.3, 800.4b): battlefield test, live-seat and controller-diff check,
//! indefinite `ADD_EFFECT` reading the seat from `r0`, and the follow-up.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile as compile_layout;
use gx_compile::routine::{compile, compile_trigger};
use gx_front::lower::index::Index;
use gx_front::ogram::{self, Release};
use gx_ir::effect::{Body, Effect, Players, Target, TargetKind};
use gx_ir::filter::{Filter, ObjRef, PlayerRef, PlayerSet, Zone};
use gx_ir::value::Value;
use gx_prog::op::{Instr, Opcode};

const REAL: [&str; 3] = [
    "5068eba6-ccf0-45f2-b0db-40f787ee3308",
    "70fbb378-d905-47cf-8c54-cc166a7867b3",
    "958c2a27-9fb1-42b4-a0ef-296584763a98",
];

fn opcodes(ops: &[gx_prog::op::d02_ir_program_filters::Op]) -> Vec<Opcode> {
    ops.iter().map(|&o| Instr::decode(o).unwrap().op).collect()
}

fn target(kind: TargetKind, players: Players) -> Target {
    Target { kind, filter: Filter::Any, players }
}

fn draw(n: i32) -> Effect {
    Effect::Draw(PlayerSet::One(PlayerRef::You), Value::Fixed(n))
}

/// Tests `already_r0`, `free_r0` (trigger), and `save_r0` register layouts.
#[test]
fn compiles_all_three_register_layouts() {
    let st = Subtypes::default();
    let p = target(TargetKind::Player, Players::Opponents);
    let o = target(TargetKind::Object(Zone::Battlefield), Players::All);

    let c1 = compile(
        &Body {
            targets: vec![p.clone(), o.clone()],
            effects: vec![Effect::GainControlThen(PlayerRef::Target(0), ObjRef::Target(1), vec![draw(1)])],
            ..Default::default()
        },
        &st,
    )
    .expect("already_r0");
    let ops1 = opcodes(&c1.ops);
    assert!(ops1.contains(&Opcode::Count) && ops1.contains(&Opcode::AddEffect) && !ops1.contains(&Opcode::Load));

    let c2 = compile_trigger(
        &Body {
            effects: vec![Effect::GainControlThen(PlayerRef::EventSubject, ObjRef::Source, vec![draw(2)])],
            ..Default::default()
        },
        &st,
        Zone::Battlefield,
    )
    .expect("free_r0");
    assert!(c2.reads_event_subject && opcodes(&c2.ops).contains(&Opcode::AddEffect) && !opcodes(&c2.ops).contains(&Opcode::Load));

    let c3 = compile(
        &Body {
            targets: vec![o, p],
            effects: vec![Effect::GainControlThen(PlayerRef::Target(1), ObjRef::Target(0), vec![draw(3)])],
            ..Default::default()
        },
        &st,
    )
    .expect("save_r0");
    assert_eq!(opcodes(&c3.ops).iter().filter(|&&x| x == Opcode::Load).count(), 3);
}

/// CR 611.2a, 613.7a: with nothing after it, the effect is made for a player who controls the
/// permanent already; the test of the controller is there only for what follows.
#[test]
fn the_controller_is_compared_only_when_something_follows() {
    let compares = |then: Vec<Effect>| {
        let body = Body {
            targets: vec![
                target(TargetKind::Player, Players::Opponents),
                target(TargetKind::Object(Zone::Battlefield), Players::All),
            ],
            effects: vec![Effect::GainControlThen(PlayerRef::Target(0), ObjRef::Target(1), then)],
            ..Default::default()
        };
        opcodes(&compile(&body, &Subtypes::default()).expect("compiles").ops).contains(&Opcode::Ne)
    };
    assert!(compares(vec![draw(1)]) && !compares(Vec::new()));
}

/// All three real faces refused solely by this shape compile in full.
#[test]
fn real_control_transfer_cards_compile() {
    let Some(dir) = ogram::default_dir() else {
        println!("gain_control_then: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("pinned release opens");
    let ix = Index::open(&rel).unwrap();
    for id in REAL {
        let lowered = ix.lower_one(id).unwrap().unwrap_or_else(|| panic!("{id} refused lowering"));
        let row = compile_layout(&lowered.card, &Subtypes::default()).unwrap_or_else(|e| panic!("{id} refused compile: {e}"));
        let mut ops = opcodes(&row.ops);
        row.abilities.iter().for_each(|a| ops.extend(opcodes(&a.ops)));
        row.triggers.iter().for_each(|t| ops.extend(opcodes(&t.ops)));
        assert!(ops.contains(&Opcode::AddEffect) && ops.contains(&Opcode::Draw), "{id}");
    }
}
