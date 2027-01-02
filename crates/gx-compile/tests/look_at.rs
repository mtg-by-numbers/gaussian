//! Compilation of `Effect::LookAtTop` and `Effect::LookAtHand` (CR 701.20e, 401.2, 402.3):
//! a `LOOK_AT` of each card, to the controller only, and no move.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile as compile_layout;
use gx_compile::routine::compile;
use gx_front::lower::index::Index;
use gx_front::ogram::{self, Release};
use gx_ir::effect::{Body, Effect, Players, Target, TargetKind};
use gx_ir::filter::{Filter, PlayerRef};
use gx_ir::value::Value;
use gx_prog::op::{Instr, Opcode};

/// A hand look, a top-card look of a library, and a top-three look of a library.
const HAND: &str = "20370c3b-231f-4d9d-8b6e-f1eb25fa4b5d";
const TOP_TARGET: &str = "0b5d49ce-7e02-4de6-8a65-bfc88ac0cf72";
const TOP_OWN: &str = "012c665c-24b1-49d6-b575-2b4ee1c3a833";

fn opcodes(ops: &[gx_prog::op::d02_ir_program_filters::Op]) -> Vec<Opcode> {
    ops.iter().map(|&o| Instr::decode(o).unwrap().op).collect()
}

fn player_target() -> Target {
    Target {
        kind: TargetKind::Player,
        filter: Filter::Any,
        players: Players::All,
    }
}

#[test]
fn look_at_top_and_hand_compile_to_look_ops_and_never_move() {
    let st = Subtypes::default();
    let body = |e| Body {
        targets: vec![player_target()],
        effects: vec![e],
        ..Default::default()
    };
    let top = |n| Effect::LookAtTop {
        by: PlayerRef::You,
        whose: PlayerRef::Target(0),
        n,
    };
    let c = compile(&body(top(Value::Fixed(3))), &st).unwrap();
    let ops = opcodes(&c.ops);
    assert_eq!(ops[0], Opcode::TakeTop);
    assert!(ops.contains(&Opcode::LookAt));
    assert!(!ops.iter().any(|o| matches!(o, Opcode::Move | Opcode::MoveSet)));
    assert_eq!(c.targets, 1);

    let c = compile(&body(Effect::LookAtHand(PlayerRef::Target(0))), &st).unwrap();
    let ops = opcodes(&c.ops);
    assert!(ops.contains(&Opcode::LookAt));
    assert!(!ops.contains(&Opcode::TakeTop));
    assert!(!ops.iter().any(|o| matches!(o, Opcode::Move | Opcode::MoveSet)));

    // CR 107.1b: no cards, or a negative number of them, is nothing to look at.
    for n in [0, -1] {
        let c = compile(&body(top(Value::Fixed(n))), &st).unwrap();
        assert!(!opcodes(&c.ops).contains(&Opcode::LookAt));
    }
}

#[test]
fn real_look_cards_compile() {
    let Some(dir) = ogram::default_dir() else {
        println!("look_at: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("pinned release opens");
    let ix = Index::open(&rel).unwrap();
    // (card, whether the look takes the top of a library first)
    for (id, library) in [(HAND, false), (TOP_TARGET, true), (TOP_OWN, true)] {
        let lowered = ix.lower_one(id).unwrap().expect("lowers");
        let row = compile_layout(&lowered.card, &Subtypes::default()).expect("compiles");
        let mut ops = opcodes(&row.ops);
        row.abilities.iter().for_each(|a| ops.extend(opcodes(&a.ops)));
        row.triggers.iter().for_each(|t| ops.extend(opcodes(&t.ops)));
        assert!(ops.contains(&Opcode::LookAt), "{id}");
        assert_eq!(ops.contains(&Opcode::TakeTop), library, "{id}");
    }
}
