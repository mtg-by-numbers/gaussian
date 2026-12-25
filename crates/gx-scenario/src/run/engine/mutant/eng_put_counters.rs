// group: EngPutCounters + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_put_counters`: engine points for a
//! replacement of the counters that would be put on a permanent (CR 122.6, 614.1a).
//! A variant is a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")`, compiled in a debug build only.

group! {
    EngPutCounters;
    /// Every kind of counter is replaced, not the named one (wrong, CR 614.1a).
    PutCountersAnyKind,
    /// Counters a permanent enters with are not put on it (wrong, CR 122.6).
    PutCountersNotOnEntry,
    /// The replacement applies twice to one event (wrong, CR 614.5).
    PutCountersAppliedTwice,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::PutCountersAnyKind, "put-counters-any-kind"),
    (M::PutCountersNotOnEntry, "put-counters-not-on-entry"),
    (M::PutCountersAppliedTwice, "put-counters-applied-twice"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::PutCountersAnyKind,
        &["614.1a"],
        &["a-real-enchantment-puts-one-more-counter-of-its-kind-on-your-creature"],
    ),
    (
        M::PutCountersNotOnEntry,
        &["122.6"],
        &[
            "a-real-creature-enters-with-one-more-counter-than-it-names",
            "a-real-artifact-enters-with-one-more-charge-counter",
        ],
    ),
    (
        M::PutCountersAppliedTwice,
        &["614.5"],
        &["a-real-doubler-doubles-the-counters-on-any-players-creature-once"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::PutCountersAnyKind, "gx-core::replace::put_counters"),
    (M::PutCountersNotOnEntry, "gx-core::replace::put_counters"),
    (M::PutCountersAppliedTwice, "gx-core::replace::put_counters"),
];
