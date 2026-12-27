// group: MayImpossible + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::may_impossible`: the engine points for a "you may" that nobody is asked because
//! it can't be done (`gx-core::exec::choice`; CR 608.2d): a tap of a permanent that has left, and a hidden card with no
//! legal target. Each is a cold wrong branch behind `gx_state::mutant::on("name")` (docs/hld/16-scenarios.md, "Engine
//! points"), compiled in a debug build only.

group! {
    MayImpossible;
    /// "You may tap it" is asked although the permanent has left (wrong, CR 608.2d, 701.26a).
    MayTapOfGoneAsked,
    /// "You may play the exiled card" is asked although the card cannot be cast (wrong, CR 608.2d).
    MayHiddenUncastableAsked,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::MayTapOfGoneAsked, "may-tap-of-gone-asked"),
    (M::MayHiddenUncastableAsked, "may-hidden-uncastable-asked"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::MayTapOfGoneAsked,
        &["701.26b"],
        &["a-real-may-untap-is-not-asked-once-the-permanent-has-left"],
    ),
    (
        M::MayHiddenUncastableAsked,
        &["608.2d"],
        &["a-real-hidden-counterspell-is-not-asked-about-with-no-spell-to-counter"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::MayTapOfGoneAsked, "gx-core::exec::choice"),
    (M::MayHiddenUncastableAsked, "gx-core::exec::choice"),
];
