//! `gx-scenario::run::engine::mutant::eng_resolving_targets`: engine points for
//! a routine's filter that names a target of the resolving spell or ability
//! (CR 115.3, 608.2b). A variant is a one-line wrong branch in
//! `gx-core` behind `gx_state::mutant::on("name")`; `CoreEngine` turns the
//! `POINTS` name on for each engine call (docs/hld/16-scenarios.md, "Engine
//! points"). Compiled in a debug build only.

group! {
    EngResolvingTargets;
    /// A routine's filter reads no target of the resolving object, so a set
    /// that names the target holds nothing of it (CR 608.2b).
    ResolvingTargetsUnread,
    /// A "may" whose chooser is read from a target that is gone counts as
    /// agreed, instead of asking nobody and not being done (CR 608.2b, 608.2d).
    MayOfDeadSeatErrors,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ResolvingTargetsUnread, "resolving-targets-unread"),
    (M::MayOfDeadSeatErrors, "may-of-dead-seat-errors"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ResolvingTargetsUnread,
        &["400.1"],
        &["a-real-graveyard-ability-returns-itself-and-its-named-target-card"],
    ),
    (
        M::MayOfDeadSeatErrors,
        &["608.2h"],
        &["a-may-asked-of-the-controller-of-a-gone-target-asks-nobody"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ResolvingTargetsUnread, "gx-core::filter_cx::targets::fill_resolving"),
    (M::MayOfDeadSeatErrors, "gx-core::exec::choice"),
];
