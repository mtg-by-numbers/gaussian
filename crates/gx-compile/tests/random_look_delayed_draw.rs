//! Compilation of `Effect::LookAtRandomInHand` (CR 701.20e) and next-upkeep
//! `Effect::DelayedTrigger` (`next: true`, CR 603.7a, 603.7b).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile as compile_layout;
use gx_compile::routine::compile;
use gx_front::lower::index::Index;
use gx_front::ogram::{self, Release};
use gx_ir::ability::{DelayedTrigger, Step, TriggerEvent};
use gx_ir::effect::{Body, Effect, Players, Target, TargetKind};
use gx_ir::filter::{Filter, PlayerRef, PlayerSet};
use gx_ir::value::Value;
use gx_prog::delayed;
use gx_prog::op::{Arg, Instr, Opcode};

const CARD_ID: &str = "17dbbca3-ac1c-4d4e-9618-3e66ac3ccd24";

fn opcodes(ops: &[gx_prog::op::d02_ir_program_filters::Op]) -> Vec<Opcode> {
    ops.iter().map(|&o| Instr::decode(o).unwrap().op).collect()
}

#[test]
fn look_at_random_in_hand_and_next_upkeep_compile() {
    let st = Subtypes::default();
    let look = |player, n| Effect::LookAtRandomInHand { player, n };
    let tgt = Target {
        kind: TargetKind::Player,
        filter: Filter::Any,
        players: Players::All,
    };
    let body = Body {
        targets: vec![tgt],
        effects: vec![look(PlayerRef::Target(0), 1)],
        ..Default::default()
    };
    let c = compile(&body, &st).unwrap();
    assert_eq!(
        &opcodes(&c.ops)[..3],
        &[Opcode::ChooseRandom, Opcode::LookAt, Opcode::Ret]
    );
    assert_eq!(c.targets, 1);

    let bad = Body {
        effects: vec![look(PlayerRef::You, 2)],
        ..Default::default()
    };
    assert_eq!(
        compile(&bad, &st).err().as_deref(),
        Some("engine:look random count")
    );

    let draw = Effect::Draw(PlayerSet::One(PlayerRef::You), Value::Fixed(1));
    let dt = DelayedTrigger {
        event: TriggerEvent::Step {
            step: Step::Upkeep,
            players: PlayerSet::All,
        },
        body: Body {
            effects: vec![draw],
            ..Default::default()
        },
        subject: None,
        once: true,
        next: true,
        hold: None,
        player: None,
        number: None,
        first: false,
        waits: None,
        combat: false,
    };
    let c = compile(
        &Body {
            effects: vec![Effect::DelayedTrigger(Box::new(dt))],
            ..Default::default()
        },
        &st,
    )
    .unwrap();
    let d = c
        .ops
        .iter()
        .map(|&o| Instr::decode(o).unwrap())
        .find(|i| i.op == Opcode::Delay)
        .unwrap();
    assert_eq!(d.args[1], Arg::Imm(delayed::PROGRAM));
    assert_eq!(d.args[2], Arg::Imm(delayed::key(false, false, true)));
}

#[test]
fn real_random_look_delayed_draw_card_compiles() {
    let Some(dir) = ogram::default_dir() else {
        println!("random_look_delayed_draw: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("pinned release opens");
    let ix = Index::open(&rel).unwrap();
    let lowered = ix.lower_one(CARD_ID).unwrap().expect("lowers");
    let row = compile_layout(&lowered.card, &Subtypes::default()).expect("compiles");
    assert_eq!(row.abilities.len(), 1);
    let ops = opcodes(&row.abilities[0].ops);
    assert!(
        ops.contains(&Opcode::ChooseRandom)
            && ops.contains(&Opcode::LookAt)
            && ops.contains(&Opcode::Delay)
    );
}
