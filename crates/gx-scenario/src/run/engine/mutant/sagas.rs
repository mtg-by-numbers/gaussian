//! `gx-scenario::run::engine::mutant::sagas`: the wrong engines of Saga cards
//! (CR 715.2 to 715.4) a card table can reach. Each reads the answer the
//! scenario program gives the engine (`program::saga`), never the scenario's
//! rows, card or observation. The Saga rules inside `gx-core` (the lore
//! turn-based action, the crossing test, the state-based action's hold) have
//! no mutant here: the mutation switch reaches the program and its hooks only.
//! The same holds for read ahead's exact-count test and its 1 to n offer
//! (`gx-core::trigger::program::chapter`, `gx-core::control::choose::chosen`);
//! only the program's answer `read_ahead` is a mutant.

group! {
    Sagas;
    /// A Saga face enters with no lore counter (CR 715.3a, 122.6).
    SagaNoEntryCounter,
    /// A Saga's final chapter number is at most three (CR 715.2d).
    FinalChapterIsThree,
    /// Any triggered ability of a Saga, not only a chapter ability, keeps it on
    /// the battlefield while it waits or is on the stack (CR 704.5s).
    SagaHeldByAnyTrigger,
    /// A Saga with read ahead is read as one without it: no chapter is chosen
    /// and it enters with one lore counter (CR 702.155a, 702.155b, 715.3b).
    ReadAheadIgnored,
    /// A Saga's final chapter number is the count of its chapter abilities, not
    /// the greatest chapter number (CR 715.2d, 715.2e).
    FinalChapterIsChapterCount,
}

/// This group declares no rule-wide row: each wrong engine breaks one case.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::SagaNoEntryCounter,
        &["715.3a", "715.3", "715.2b", "122.6"],
        &["a-saga-enters-with-a-lore-counter-and-chapter-i-triggers"],
    ),
    (
        M::FinalChapterIsThree,
        &["715.2d"],
        &[
            "a-four-chapter-saga-with-three-lore-counters-stays",
            "read-ahead-choosing-chapter-3-triggers-only-chapter-iii-that-turn",
            "read-ahead-a-lore-counter-later-that-turn-triggers-the-next-chapter",
        ],
    ),
    (
        M::SagaHeldByAnyTrigger,
        &["704.5s"],
        &["a-sagas-non-chapter-trigger-on-the-stack-does-not-keep-it"],
    ),
    (
        M::ReadAheadIgnored,
        &["702.155", "702.155a", "702.155b", "715.3b"],
        &[
            "read-ahead-choosing-chapter-3-triggers-only-chapter-iii-that-turn",
            "read-ahead-a-lore-counter-later-that-turn-triggers-the-next-chapter",
            "read-ahead-the-choice-offers-1-to-the-final-chapter-number",
        ],
    ),
    (
        M::FinalChapterIsChapterCount,
        &["715.2d", "715.2e"],
        &["the-final-chapter-is-the-greatest-number-not-the-count-of-chapters"],
    ),
];
