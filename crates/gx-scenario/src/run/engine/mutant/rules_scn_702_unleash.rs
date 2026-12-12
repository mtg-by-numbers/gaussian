// group: Rules702Unleash + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::rules_scn_702_unleash`: engine points for
//! unleash (CR 702.98a). A variant is a one-line wrong branch in `gx-core`
//! behind `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name
//! on for each engine call (docs/hld/16-scenarios.md, "Engine points").
//! Compiled in a debug build only.

group! {
    Rules702Unleash;
    /// A creature that entered with unleash and a +1/+1 counter may block
    /// (wrong, CR 702.98a).
    MayBlockWithUnleash,
    /// A creature that declined unleash's counter enters with it anyway
    /// (wrong, CR 702.98a).
    DeclineStillAddsCounter,
    /// A creature with unleash can't block even after its +1/+1 counter is
    /// gone (wrong, CR 702.98a).
    BlocksAfterCounterLost,
    /// A creature that lost all abilities still can't block while it has a
    /// +1/+1 counter and the unleash mark (wrong, CR 702.98a, 613.1f).
    UnleashOutlivesAbility,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::MayBlockWithUnleash, "unleash-can-block"),
    (M::DeclineStillAddsCounter, "unleash-decline-keeps-counter"),
    (M::BlocksAfterCounterLost, "unleash-blocks-without-counter"),
    (M::UnleashOutlivesAbility, "unleash-outlives-ability"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::MayBlockWithUnleash,
        &["702.98a"],
        &["an-unleashed-creature-with-a-counter-cannot-block"],
    ),
    (
        M::DeclineStillAddsCounter,
        &["702.98a"],
        &["a-real-unleash-creature-enters-with-a-counter-or-not"],
    ),
    (
        M::BlocksAfterCounterLost,
        &["702.98a"],
        &["an-unleashed-creature-that-loses-its-counter-can-block"],
    ),
    (
        M::UnleashOutlivesAbility,
        &["702.98a"],
        &["an-unleashed-creature-that-loses-all-abilities-can-block"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::MayBlockWithUnleash, "gx-core::control::combat::block"),
    (M::DeclineStillAddsCounter, "gx-core::control::replace::entry"),
    (M::BlocksAfterCounterLost, "gx-core::chosen"),
    (M::UnleashOutlivesAbility, "gx-core::control::combat::rule"),
];
