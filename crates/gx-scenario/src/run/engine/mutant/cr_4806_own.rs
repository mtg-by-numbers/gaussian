// group: Cr4806Own + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_4806_own`: a wrong engine of its own
//! for ids whose only kill belonged to a neighbour id (#4806, one id per
//! kill). Each row names exactly one id and the scenario stem it must fail.
//! The scenarios use their own made-up cards: no real card is the point of
//! a deck rule.

use gx_prog::card::{DeckFacts, Kinds};

group! {
    Cr4806Own;
    /// A legendary card of any type reads as a creature, so it can lead a
    /// deck (CR 903.3).
    LegendaryAnyTypeLeads,
    /// A conniving permanent gets two +1/+1 counters, not one, for a nonland
    /// discard (CR 701.50a).
    ConniveTwoCounters,
}

/// No row is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong engine, its one CR id and the scenario stem it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::LegendaryAnyTypeLeads,
    &["903.3"],
    &["a-commander-is-a-legendary-creature"],
), (
    M::ConniveTwoCounters,
    &["701.50a"],
    &["connive-draws-discards-then-counts-a-nonland"],
)];

/// The module each wrong engine breaks (the rule-map Home column).
pub const HOMES: &[(M, &str)] = &[
    (M::LegendaryAnyTypeLeads, "gx-prog::format"),
    (M::ConniveTwoCounters, "gx-compile::routine::keyword_act"),
];

impl super::hooks::Hooks for M {
    fn deck_facts(self, f: &mut DeckFacts) {
        if self == M::LegendaryAnyTypeLeads && f.kinds.has(Kinds::LEGENDARY) {
            f.kinds = f.kinds.or(Kinds::CREATURE);
        }
    }

    fn text(self, t: &str) -> Option<String> {
        (self == M::ConniveTwoCounters).then(|| t.replace("ADD_COUNTERS r0, #1, r5", "ADD_COUNTERS r0, #2, r5"))
    }
}
