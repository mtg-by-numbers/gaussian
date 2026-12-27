// group: Held + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::held`: the engine points for a delayed
//! trigger record's held-object set (CR 603.7c, 400.7, 800.4a). A variant is a
//! one-line wrong branch in `gx-core` behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

#![allow(clippy::enum_variant_names)]

group! {
    Held;
    /// A held delayed trigger carries every held row whose delayed record has
    /// the same source, mixing objects across resolutions (CR 603.7c).
    HeldBySource,
    /// A held delayed trigger keeps held objects that are no longer the same
    /// object when it fires (CR 400.7).
    HeldDepartedKept,
    /// Ending a held delayed record skips `LinkClear` on its held rows, so
    /// reused delayed rows inherit stale held objects (CR 603.7c, 800.4a).
    HeldRowsKept,
    /// A once-only held delayed record is not ended when it fires (CR 603.7b).
    HeldNotOnce,
    /// A delayed trigger forgets an object that was gone before the trigger was made (CR 608.2h).
    HeldGoneObjectForgotten,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::HeldBySource, "held-by-source"),
    (M::HeldDepartedKept, "held-departed-kept"),
    (M::HeldRowsKept, "held-rows-kept"),
    (M::HeldNotOnce, "held-not-once"),
    (M::HeldGoneObjectForgotten, "held-gone-object-forgotten"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::HeldBySource,
        &["603.7c"],
        &["a-delayed-trigger-holds-only-what-its-own-resolution-exiled"],
    ),
    (
        M::HeldDepartedKept,
        &["603.7c", "400.7"],
        &["a-delayed-trigger-holds-only-what-its-own-resolution-exiled"],
    ),
    (
        M::HeldRowsKept,
        &["603.7c", "800.4d"],
        &["a-held-delayed-trigger-of-a-seat-that-left-ends-with-its-objects"],
    ),
    (
        M::HeldNotOnce,
        &["603.7c"],
        &["a-delayed-trigger-holds-only-what-its-own-resolution-exiled"],
    ),
    (
        M::HeldGoneObjectForgotten,
        &["608.2h"],
        &[
            "a-real-delayed-copy-is-of-the-artifact-that-was-sacrificed",
            "a-real-delayed-copy-is-of-its-own-source-that-was-sacrificed",
            "a-real-delayed-copy-is-of-the-token-that-was-sacrificed",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::HeldBySource, "gx-core::trigger::held"),
    (M::HeldDepartedKept, "gx-core::trigger::held"),
    (M::HeldRowsKept, "gx-core::trigger::held"),
    (M::HeldNotOnce, "gx-core::trigger"),
    (M::HeldGoneObjectForgotten, "gx-core::exec::delay"),
];
