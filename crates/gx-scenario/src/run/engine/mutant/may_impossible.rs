// group: MayImpossible + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::may_impossible`: the engine points for a "you may" that nobody is asked because
//! it can't be done (`gx-core::exec::choice`; CR 608.2d): a tap of a permanent that has left, a hidden card with no
//! legal target, and a life gain of a player who can't gain life. Each is a cold wrong branch behind
//! `gx_state::mutant::on("name")` (docs/hld/16-scenarios.md, "Engine points"), compiled in a debug build only.

group! {
    MayImpossible;
    /// "You may tap it" is asked although the permanent has left (wrong, CR 608.2d, 701.26a).
    MayTapOfGoneAsked,
    /// "You may play the exiled card" is asked although the card cannot be cast (wrong, CR 608.2d).
    MayHiddenUncastableAsked,
    /// "You may gain life" is asked of a player who can't gain life, and "if you do" follows (wrong, CR 118.12, 119.7).
    StoppedGainOffered,
    /// A creature that can't be turned face up offers the action to do so (wrong, CR 101.2, 116.2b).
    BarredTurnUpOffered,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::MayTapOfGoneAsked, "may-tap-of-gone-asked"),
    (M::MayHiddenUncastableAsked, "may-hidden-uncastable-asked"),
    (M::StoppedGainOffered, "stopped-gain-offered"),
    (M::BarredTurnUpOffered, "barred-turn-up-offered"),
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
    (
        M::StoppedGainOffered,
        &["118.12"],
        &["a-real-may-gain-life-is-no-choice-for-a-player-who-cannot-gain"],
    ),
    (
        M::BarredTurnUpOffered,
        &["116.2b"],
        &["a-real-aura-keeps-a-manifested-creature-card-from-being-turned-up-for-its-mana-cost"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::MayTapOfGoneAsked, "gx-core::exec::choice"),
    (M::MayHiddenUncastableAsked, "gx-core::exec::choice"),
    (M::StoppedGainOffered, "gx-core::exec::choice"),
    (M::BarredTurnUpOffered, "gx-core::control::special"),
];
