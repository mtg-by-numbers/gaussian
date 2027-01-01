//! `gx-bench::real::case`: the real-card program's Case gates (CR 720.3a,
//! 720.3c) as `gx-view` reads them: `Program::has_cases`,
//! `Program::static_requires_solved`, `Program::trigger_case_gate`,
//! `Program::ability_requires_solved` and `Program::trigger_solves_by_routine`
//! of [`super::RealBook`].
//!
//! A card lowered as a Case compiles through
//! `gx_compile::case::compile_case`, whose [`CaseRows`] say which statics,
//! triggers and activated abilities work only while the Case is solved, and
//! which trigger is the to-solve trigger. [`Cases`] keeps those rows by card id
//! and answers "ungated" for a card with none.
//!
//! Cost: one table built with the program; each read is one index and one
//! slice. A program whose cards have no Case says so once, through `any()`, so
//! `ce` and the trigger index never ask per slot.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use gx_compile::case::{CaseBar, CaseRows, GATE_NONE, GATE_SOLVED, GATE_TO_SOLVE, compile_case};
use gx_compile::filter::{Refusal, Subtypes};
use gx_compile::layout::{Row, compile};
use gx_front::lower::Lowered;
use gx_view::ce::part::case_gate;

// `gx-compile` has no `gx-view` edge, so a program maps the gate numbers it
// records onto the ones the engine reads: they must agree.
const _: () = assert!(GATE_NONE == case_gate::NONE);
const _: () = assert!(GATE_SOLVED == case_gate::REQUIRES_SOLVED);
const _: () = assert!(GATE_TO_SOLVE == case_gate::TO_SOLVE);

/// The row of one lowered card and, for a Case, its gates (CR 720.3a,
/// 720.3c): a face carrying [`Lowered::case`] through [`compile_case`], every
/// other card through [`compile`].
pub fn compile_with_gates(l: &Lowered, st: &Subtypes) -> Result<(Row, Option<CaseRows>), Refusal> {
    let Some(m) = l.case else {
        return compile(&l.card, st).map(|r| (r, None));
    };
    let bar = CaseBar {
        to_solve: m.to_solve,
        solved_first: m.solved_first,
    };
    compile_case(&l.card, bar, st).map(|(r, c)| (r, Some(c)))
}

/// The rows of `cards` (every non-Case through [`super::compile_row`]) and
/// their Case gates.
pub fn compile_all(cards: &[&Lowered], st: &Subtypes) -> Result<(Vec<Row>, Cases), Refusal> {
    let mut rows = Vec::with_capacity(cards.len());
    let mut gates = Vec::with_capacity(cards.len());
    for l in cards {
        let (row, g) = if l.case.is_some() {
            compile_with_gates(l, st)?
        } else {
            (super::compile_row(l, st)?, None)
        };
        rows.push(row);
        gates.push(g);
    }
    Ok((rows, Cases::of(gates)))
}

/// The Case gates of every card, by card id - 1.
pub struct Cases {
    by_card: Vec<Option<CaseRows>>,
    any: bool,
}

impl Cases {
    /// The gates of the cards, in card-id order (card id = index + 1).
    pub fn of(by_card: Vec<Option<CaseRows>>) -> Self {
        let any = by_card.iter().any(Option::is_some);
        Self { by_card, any }
    }

    fn of_card(&self, card: u16) -> Option<&CaseRows> {
        usize::from(card)
            .checked_sub(1)
            .and_then(|k| self.by_card.get(k))
            .and_then(Option::as_ref)
    }

    /// Whether some card is a Case (`Program::has_cases`).
    pub fn any(&self) -> bool {
        self.any
    }

    /// Whether static `i` of card id `card` works only while solved (CR 720.3c).
    pub fn static_solved(&self, card: u16, i: u8) -> bool {
        self.of_card(card)
            .and_then(|c| c.static_solved.get(usize::from(i)))
            .copied()
            .unwrap_or(false)
    }

    /// Whether player rule `i` of card id `card` works only while solved (CR 720.3c).
    pub fn rule_solved(&self, card: u16, i: u8) -> bool {
        self.of_card(card)
            .and_then(|c| c.rule_solved.get(usize::from(i)))
            .copied()
            .unwrap_or(false)
    }

    /// Whether replacement definition `i` of card id `card` works only while solved (CR 720.3c).
    pub fn repl_solved(&self, card: u16, i: u8) -> bool {
        self.of_card(card)
            .and_then(|c| c.repl_solved.get(usize::from(i)))
            .copied()
            .unwrap_or(false)
    }

    /// The gate of trigger `i` of card id `card` (`case_gate`).
    pub fn trigger_gate(&self, card: u16, i: u8) -> u8 {
        self.of_card(card)
            .and_then(|c| c.trigger_gate.get(usize::from(i)))
            .copied()
            .unwrap_or(GATE_NONE)
    }

    /// Whether activated ability `i` of card id `card` works only while solved
    /// (CR 720.3c).
    pub fn ability_solved(&self, card: u16, i: u8) -> bool {
        self.of_card(card)
            .and_then(|c| c.ability_solved.get(usize::from(i)))
            .copied()
            .unwrap_or(false)
    }

    /// Whether trigger `i` of card id `card` is its Case's to-solve trigger
    /// (CR 720.3a).
    pub fn solves(&self, card: u16, i: u8) -> bool {
        self.of_card(card)
            .is_some_and(|c| c.solve_trigger == Some(i))
    }
}
