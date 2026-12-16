//! `gx-scenario::run::engine::mutant::eng_lki_counters`: the engine point for
//! the counters a departed source keeps in its last-known row (CR 608.2h,
//! 122.2). A variant is a one-line wrong branch behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    EngLkiCounters;
    /// The departing source's counters are not written to the last-known
    /// row's spill pool entries, so the ability that reads them as the source
    /// last existed finds none (CR 608.2h, 122.2).
    LkiCountersDropped,
    /// A count of the counters of every kind stops at the first kind the
    /// object holds, so an object with two kinds counts one (CR 122.1 broken).
    CountAllKindsFirstOnly,
    /// A count of what is attached to an ability's source reads the live
    /// board when the source is gone, not what was attached to it as it left
    /// (CR 113.7a, 608.2h).
    CountAttachedReadsLiveBoard,
    /// A count of what was attached to a gone source takes an attached card
    /// that changed zones since for a new object in its slot, and leaves it
    /// out where the rule counts it (CR 400.7, 608.2h).
    CountAttachedIncarnationOnly,
    /// Doubling every kind of counter an object holds doubles only the first
    /// kind, so an object with two kinds keeps the second as it was (CR 701.10e).
    EachKindDoublesFirstOnly,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::LkiCountersDropped, "lki-counters-dropped"),
    (M::CountAllKindsFirstOnly, "count-all-kinds-first-only"),
    (M::CountAttachedReadsLiveBoard, "count-attached-reads-live-board"),
    (M::CountAttachedIncarnationOnly, "count-attached-incarnation-only"),
    (M::EachKindDoublesFirstOnly, "each-kind-doubles-first-only"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::LkiCountersDropped,
        &["608.2h"],
        &[
            "a-sacrificed-source-keeps-the-counters-it-last-had",
            "a-sacrificed-source-passes-a-counter-test-it-last-met",
        ],
    ),
    (
        M::CountAllKindsFirstOnly,
        &["122.1a"],
        &["a-count-of-every-counter-kind-is-the-sum-over-the-kinds"],
    ),
    (
        M::CountAttachedReadsLiveBoard,
        &["608.2h"],
        &[
            "a-count-of-what-was-attached-reads-last-known-information",
            "a-count-of-what-was-attached-counts-one-that-left-since",
        ],
    ),
    (
        M::CountAttachedIncarnationOnly,
        &["608.2h"],
        &["a-count-of-what-was-attached-counts-a-card-that-moved-beside-a-token"],
    ),
    (
        M::EachKindDoublesFirstOnly,
        &["122.1a"],
        &[
            "doubling-each-kind-of-counter-on-a-target",
            "doubling-each-kind-on-two-targets-reads-each-number-first",
            "removing-all-counters-takes-every-kind-off-the-target",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::LkiCountersDropped,
        "gx-state::event::emit::triggers::spill",
    ),
    (M::CountAllKindsFirstOnly, "gx-core::exec::counters"),
    (M::CountAttachedReadsLiveBoard, "gx-core::exec::each"),
    (M::CountAttachedIncarnationOnly, "gx-core::exec::each"),
    (M::EachKindDoublesFirstOnly, "gx-core::exec::seat_ops"),
];
