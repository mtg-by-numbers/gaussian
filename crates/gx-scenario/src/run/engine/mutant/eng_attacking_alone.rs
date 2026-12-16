// group: EngAttackingAlone + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_attacking_alone`: the engine points
//! for "attacking a player alone" (CR 506.6). A variant is a one-line wrong
//! branch in `gx-core` behind `gx_state::mutant::on("name")`; `CoreEngine`
//! turns the `POINTS` name on for each engine call (docs/hld/16-scenarios.md,
//! "Engine points"). Compiled in a debug build only.

group! {
    EngAttackingAlone;
    /// The test counts every attacker, whoever it attacks, so a creature is
    /// never alone while another seat is attacked too (CR 506.6).
    AloneCountsEveryDefender,
    /// The test holds for any attacker, so a creature attacking beside another
    /// one at the same player is still alone (CR 506.6).
    AloneIgnoresOthers,
    /// The enchanted creature's test reads the Aura's own slot, so the host
    /// is never alone and a lone attacker can be blocked (CR 506.6, 303.4).
    HostAloneReadsSource,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::AloneCountsEveryDefender, "alone-counts-every-defender"),
    (M::AloneIgnoresOthers, "alone-ignores-others"),
    (M::HostAloneReadsSource, "host-alone-reads-source"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AloneCountsEveryDefender,
        &["506.6"],
        &["a-creature-attacking-a-player-alone-is-unblockable-while-others-attack-another-player"],
    ),
    (
        M::AloneIgnoresOthers,
        &["506.6"],
        &["a-creature-attacking-beside-another-at-the-same-player-is-not-alone"],
    ),
    (
        M::HostAloneReadsSource,
        &["506.6"],
        &["an-enchanted-creature-attacking-a-player-alone-is-unblockable-while-others-attack-another-player"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AloneCountsEveryDefender, "gx-core::control::combat::checks"),
    (M::AloneIgnoresOthers, "gx-core::control::combat::checks"),
    (M::HostAloneReadsSource, "gx-core::control::combat::checks"),
];
