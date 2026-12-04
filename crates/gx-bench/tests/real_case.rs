//! Real Case enchantments: the to-solve trigger and the solved-only gates a
//! lowered Case carries reach the engine through [`RealBook`]'s [`Program`]
//! methods (D-M2, CR 720.3a, 720.3c). The expected side is
//! `gx_compile::case::compile_case` on the same card.

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_compile::case::{CaseBar, CaseRows, compile_case};
use gx_compile::filter::Subtypes;
use gx_front::ir::card::Layout;
use gx_front::lower::{self, CaseMarks, Lowered};
use gx_front::ogram;
use gx_view::ce::part::case_gate;
use gx_view::derive::Program;

const ABILITIES: u16 = 0x2800;
const TRIGGERS: u16 = 0x4800;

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
    let l = all
        .iter()
        .find(|l| l.layout == Layout::Case)
        .expect("a Case face lowers");
    let m: CaseMarks = l.case.expect("marks");
    let bar = CaseBar {
        to_solve: m.to_solve,
        solved_first: m.solved_first,
    };
    let (_, want) = compile_case(&l.card, bar, &Subtypes::default()).expect("compiles");
    assert_serves(l, &want);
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
