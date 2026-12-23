// group: GoneHostShuffle + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::gone_host_shuffle`: engine points for the owner of an enchanted object that has
//! left while the ability waited (`gx-core::act::lki`; CR 608.2h, 701.24c). A variant is a one-line wrong branch in
//! `gx-core` behind `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    GoneHostShuffle;
    /// The library is not shuffled when the object is gone (wrong, CR 701.24c).
    GoneHostHasNoOwner,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::GoneHostHasNoOwner, "departed-host-owner-unread")];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::GoneHostHasNoOwner,
    &["701.24c"],
    &[
        "a-real-aura-that-moved-shuffles-for-the-owner-of-its-new-creature",
        "a-real-creature-that-died-still-has-its-owners-library-shuffled",
        "a-real-creature-that-left-still-has-its-owners-library-shuffled",
        "a-real-token-that-is-gone-still-has-its-owners-library-shuffled",
    ],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::GoneHostHasNoOwner, "gx-core::act")];
