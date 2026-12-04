//! `gx-scenario::run::engine::mutant::m1_s5`: the wrong engines of the
//! M1S-5 lane. A counters-put trigger that ignores its once-each-turn limit
//! (CR 603.2h) fires again the same turn, so the scenario's second counter
//! draws a card and the second `library` expectation fails.

use super::hooks::Hooks;

group! {
    M1S5;
    /// The once-each-turn limit on a counters-put trigger is dropped: the
    /// row fires on every counters event (CR 603.2h broken).
    CountersTriggerIgnoresItsLimit,
    /// The once-each-turn limit on any other trigger row is dropped: the
    /// row fires on every event, and once per event of a batch (CR 603.2h
    /// broken).
    TriggerIgnoresOnceEachTurn,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CountersTriggerIgnoresItsLimit,
        &["603.2h"],
        &["a-counters-put-trigger-fires-once-each-turn"],
    ),
    (
        M::TriggerIgnoresOnceEachTurn,
        &["603.2h"],
        &["a-dies-trigger-fires-only-once-each-turn"],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[];

/// The snapshot and hook plan of this group's wrong engine: it changes a
/// compiled trigger row, so no engine snapshot is read.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::NONE
}

impl Hooks for M {}
