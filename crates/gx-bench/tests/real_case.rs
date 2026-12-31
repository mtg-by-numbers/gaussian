//! Real Case enchantments: the to-solve trigger and the solved-only gates a
//! lowered Case carries reach the engine through [`RealBook`]'s [`Program`]
//! methods (D-M2, CR 720.3a, 720.3c). The expected side is
//! `gx_compile::case::compile_case` on the same card.

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_bench::real::case::compile_with_gates;
use gx_compile::case::{CaseBar, CaseRows, compile_case};
use gx_compile::filter::Subtypes;
use gx_front::ir::card::Layout;
use gx_front::lower::{self, CaseMarks, Lowered};
use gx_front::ogram;
use gx_prog::op::{Arg, Instr, Opcode};
use gx_view::ce::part::case_gate;
use gx_view::derive::Program;

const ABILITIES: u16 = 0x2C00;
const TRIGGERS: u16 = 0x4C00;

/// Every answer the program gives for card id 1 must be what `want` recorded.
fn assert_serves(l: &Lowered, want: &CaseRows) {
    let book = RealBook::of(&[l]).expect("the Case enters the real program");
    assert!(book.has_cases());
    for (i, &s) in want.static_solved.iter().enumerate() {
        assert_eq!(book.static_requires_solved(1, 0, i as u8), s, "static {i}");
    }
    for (i, &g) in want.trigger_gate.iter().enumerate() {
        assert_eq!(book.trigger_case_gate(1, 0, i as u8), g, "trigger {i}");
        let routine = TRIGGERS + 8 + i as u16;
        assert_eq!(
            book.trigger_solves_by_routine(routine),
            want.solve_trigger == Some(i as u8),
            "trigger {i} solves"
        );
        assert_eq!(
            g == case_gate::TO_SOLVE,
            want.solve_trigger == Some(i as u8)
        );
    }
    for (i, &s) in want.ability_solved.iter().enumerate() {
        assert_eq!(
            book.ability_requires_solved(ABILITIES + 8 + i as u16),
            s,
            "ability {i}"
        );
    }
    assert!(want.solve_trigger.is_some());
}

#[test]
fn a_lowered_case_reaches_the_real_program() {
    let Some(dir) = ogram::default_dir() else {
        println!("real_case: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let all = lower::cached(&rel).expect("the release lowers");
    // The first Case that compiles: one may lower whose abilities the compiler refuses.
    let rows = |l: &Lowered| {
        let m: CaseMarks = l.case.expect("marks");
        let bar = CaseBar {
            to_solve: m.to_solve,
            solved_first: m.solved_first,
        };
        compile_case(&l.card, bar, &Subtypes::default()).ok()
    };
    let mut cases = all.iter().filter(|l| l.layout == Layout::Case);
    let (l, (_, want)) = cases
        .find_map(|l| Some((l, rows(l)?)))
        .expect("a Case face compiles");
    assert_serves(l, &want);
}

/// CR 603.4, 720.3a: `gx-core` tells that a to-solve routine was left by its
/// false intervening "if" by the routine's shape (`JUMP_IF rD, #next`, `RET`,
/// next:, then `RET`s alone). Every Case that compiles must have that shape.
#[test]
fn every_to_solve_routine_leaves_a_false_if_by_the_jumped_ret() {
    let Some(dir) = ogram::default_dir() else {
        println!("real_case: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let all = lower::cached(&rel).expect("the release lowers");
    let st = Subtypes::default();
    let (mut cards, mut bad) = (0usize, Vec::new());
    for l in all.iter().filter(|l| l.case.is_some()) {
        let Ok((_, Some(want))) = compile_with_gates(l, &st) else {
            continue;
        };
        cards += 1;
        let book = RealBook::of(&[l]).expect("a compiled Case enters the program");
        let i = want.solve_trigger.expect("a to-solve trigger");
        let ops = book.trigger(1, 0, i).expect("its row").effect.ops;
        let ins: Vec<Instr> = ops
            .iter()
            .map(|&op| Instr::decode(op).expect("decodes"))
            .collect();
        let ret = ins.iter().position(|x| x.op == Opcode::Ret);
        let ok = ret.is_some_and(|p| {
            p > 0
                && ins[p - 1].op == Opcode::JumpIf
                && matches!(ins[p - 1].args[1], Arg::Imm(t) if usize::from(t) == p + 1)
                && ins.len() > p + 1
                && ins[p..].iter().all(|x| x.op == Opcode::Ret)
        });
        if !ok {
            bad.push((
                l.oracle_id.clone(),
                ins.iter().map(|x| x.op).collect::<Vec<_>>(),
            ));
        }
    }
    println!("real_case: to-solve routines={cards}");
    assert!(cards > 0, "no Case compiles");
    assert!(bad.is_empty(), "other shapes: {bad:?}");
}

#[test]
fn a_card_that_is_not_a_case_has_no_gates() {
    let l = Lowered {
        card: gx_front::ir::card::Card {
            types: vec![gx_front::ir::filter::CardType::Enchantment],
            ..Default::default()
        },
        ..Lowered::default()
    };
    let book = RealBook::of(&[&l]).expect("enters");
    assert!(!book.has_cases());
    assert_eq!(book.trigger_case_gate(1, 0, 0), case_gate::NONE);
    assert!(!book.trigger_solves_by_routine(TRIGGERS));
    assert!(!book.ability_requires_solved(ABILITIES));
}
