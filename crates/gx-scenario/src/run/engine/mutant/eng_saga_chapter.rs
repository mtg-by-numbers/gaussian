//! `gx-scenario::run::engine::mutant::eng_saga_chapter`: engine points for the
//! Saga chapter crossing test (CR 715.1a, 715.2b). A variant is a one-line
//! wrong branch in `gx-core` behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build
//! only. To add one: a variant, a `POINTS` row, a `SCOPED` row, a `HOMES` row
//! and the `on(..)` call site.

group! {
    EngSagaChapter;
    /// A chapter ability triggers only when the lore count becomes exactly its
    /// number, so a batch crossing several numbers misses all but the last
    /// (CR 715.2b "became at least N").
    ChapterExactCount,
    /// A chapter ability triggers whenever the lore count is at least its
    /// number after the counters, without the count having been below it
    /// before (CR 715.2b "was less than N").
    ChapterIgnoresCountBefore,
    /// A Saga that is also a creature has no chapter abilities, as if the
    /// creature type replaced the Saga frame (CR 715.1a).
    CreatureSagaNoChapters,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ChapterExactCount, "chapter-exact-count"),
    (M::ChapterIgnoresCountBefore, "chapter-ignores-count-before"),
    (M::CreatureSagaNoChapters, "creature-saga-no-chapters"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ChapterExactCount,
        &["715.2b"],
        &["two-lore-counters-at-once-trigger-chapters-ii-and-iii"],
    ),
    (
        M::ChapterIgnoresCountBefore,
        &["715.2b"],
        &[
            "a-lore-counter-removed-then-added-again-triggers-that-chapter-again",
            "proliferate-adds-a-lore-counter-and-the-next-chapter-triggers",
        ],
    ),
    (
        M::CreatureSagaNoChapters,
        &["715.1", "715.1a"],
        &["a-creature-saga-attacks-then-is-sacrificed-after-its-final-chapter"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ChapterExactCount, "gx-core::trigger::program::chapter"),
    (M::ChapterIgnoresCountBefore, "gx-core::trigger::program::chapter"),
    (M::CreatureSagaNoChapters, "gx-core::trigger::program::chapter"),
];
