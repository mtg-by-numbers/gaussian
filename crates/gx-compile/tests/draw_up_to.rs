//! Compiling "a player draws up to N cards" (CR 121.2, 608.2d): one
//! `CHOOSE_VALUE` of N + 1 options posed to the player who draws, then one
//! `DRAW` of the answer. The bodies are invented IR: no card text.

gx_alloc::install!();

use gx_compile::layout::compile as compile_card;
use gx_compile::filter::Subtypes;
use gx_front::lower::index::Index;
use gx_front::ogram::{self, Release};
use gx_compile::routine::{self, Compiled};
use gx_ir::effect::{Body, Effect, Players, Target, TargetKind};
use gx_ir::filter::PlayerRef;
use gx_ir::value::Value;
use gx_prog::op::{Arg, Instr, OPTION_BASE, OPTION_DRAWS, OPTION_LIVE, Opcode};

fn body(player: PlayerRef, n: Value) -> Result<Compiled, String> {
    let b = Body {
        targets: vec![Target {
            kind: TargetKind::Player,
            filter: gx_ir::filter::Filter::Any,
            players: Players::All,
        }],
        effects: vec![Effect::DrawUpTo { player, n }],
        ..Default::default()
    };
    routine::compile(&b, &Subtypes::default())
}

fn instrs(c: &Compiled) -> Vec<Instr> {
    c.ops.iter().map(|o| Instr::decode(*o).expect("decodes")).collect()
}

/// One question with N + 1 answers, asked of the drawing seat, then the draw.
#[test]
fn one_choice_of_n_plus_one_then_the_draw() {
    let c = body(PlayerRef::Target(0), Value::Fixed(3)).expect("compiles");
    let ins = instrs(&c);
    let ask: Vec<_> = ins.iter().filter(|i| i.op == Opcode::ChooseValue).collect();
    assert_eq!(ask.len(), 1, "one question, never N yes or no: {ins:?}");
    assert_eq!(ask[0].args[1], Arg::Imm((OPTION_BASE + 4) | OPTION_LIVE | OPTION_DRAWS), "answers 0 to 3");
    let at = |op: Opcode| ins.iter().position(|i| i.op == op).expect("op present");
    assert!(at(Opcode::ChooseValue) < at(Opcode::Draw));
    let draw = &ins[at(Opcode::Draw)];
    // The answer register is the draw's count; the same seat is asked and draws.
    assert_eq!(draw.args[1], Arg::Reg(match ask[0].args[0] { Arg::Reg(r) => r, a => panic!("{a:?}") }));
    assert_eq!(draw.args[0], ask[0].args[2], "the asked seat draws");
    // Not the controller: a target player's register, not `ctx.controller`.
    let you = body(PlayerRef::You, Value::Fixed(3)).expect("compiles");
    let you_ask = instrs(&you).into_iter().find(|i| i.op == Opcode::ChooseValue).expect("ask");
    assert_ne!(ask[0].args[2], you_ask.args[2]);
}

/// A count outside 1 to 7 and a computed count keep a refusal by name.
#[test]
fn counts_the_engine_cannot_pose_refuse() {
    for n in [Value::Fixed(0), Value::Fixed(8), Value::Fixed(-1), Value::X] {
        let e = body(PlayerRef::You, n.clone()).expect_err("refuses");
        assert!(e.contains("draw up to"), "{n:?}: {e}");
    }
    assert!(body(PlayerRef::You, Value::Fixed(7)).is_ok(), "7 + 1 = OPTION_MAX answers");
}

/// Each other seat draws up to three (a trigger), every seat up to seven (a
/// spell): both real cards compile, one `CHOOSE_VALUE` and one `DRAW` in a seat loop.
#[test]
fn real_draw_up_to_cards_compile() {
    let Some(dir) = ogram::default_dir() else {
        println!("draw_up_to: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("pinned release opens");
    let idx = Index::open(&rel).expect("index opens");
    for (id, answers) in [
        ("8ccb3bca-73da-450d-a9d0-61d3e2bd05a5", 4),
        ("f9b02a7c-c122-4282-90e2-81fcfa663193", 8),
    ] {
        let lowered = idx.lower_one(id).expect("lookup ok").expect("lowers");
        let row = compile_card(&lowered.card, &Subtypes::default()).expect("compiles");
        let all: Vec<Instr> = row
            .ops
            .iter()
            .chain(row.triggers.iter().flat_map(|t| t.ops.iter()))
            .map(|o| Instr::decode(*o).expect("decodes"))
            .collect();
        let ask = all.iter().find(|i| i.op == Opcode::ChooseValue).expect("asks");
        assert_eq!(ask.args[1], Arg::Imm((OPTION_BASE + answers) | OPTION_LIVE | OPTION_DRAWS), "{id}");
        assert!(all.iter().any(|i| i.op == Opcode::Draw), "{id}");
    }
}
