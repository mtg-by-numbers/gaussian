//! `gx-scenario::run::engine::mutant::sagas`: the wrong engines of Saga cards
//! (CR 715.2 to 715.4) a card table can reach. Each reads the answer the
//! scenario program gives the engine (`program::saga`), never the scenario's
//! rows, card or observation. The Saga rules inside `gx-core` (the lore
//! turn-based action, the crossing test, the state-based action's hold) have
//! no mutant here: the mutation switch reaches the program and its hooks only.

group! {
    Sagas;
    /// A Saga face enters with no lore counter (CR 715.3a, 122.6).
    SagaNoEntryCounter,
    /// A Saga's final chapter number is at most three (CR 715.2d).
    FinalChapterIsThree,
    /// Any triggered ability of a Saga, not only a chapter ability, keeps it on
    /// the battlefield while it waits or is on the stack (CR 704.5s).
    SagaHeldByAnyTrigger,
}

/// This group declares no rule-wide row: each wrong engine breaks one case.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::SagaNoEntryCounter,
        &["715.3a", "122.6"],
        &["a-saga-enters-with-a-lore-counter-and-chapter-i-triggers"],
    ),
    (
        M::FinalChapterIsThree,
        &["715.2d"],
        &["a-four-chapter-saga-with-three-lore-counters-stays"],
    ),
    (
        M::SagaHeldByAnyTrigger,
        &["704.5s"],
        &["a-sagas-non-chapter-trigger-on-the-stack-does-not-keep-it"],
    ),
];
