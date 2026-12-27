// group: EngAttackingAlone + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_attacking_alone`: the engine points
//! for "attacking alone" (CR 506.5). A variant is a one-line wrong
//! branch in `gx-core` behind `gx_state::mutant::on("name")`; `CoreEngine`
//! turns the `POINTS` name on for each engine call (docs/hld/16-scenarios.md,
//! "Engine points"). Compiled in a debug build only.

group! {
    EngAttackingAlone;
    /// The test counts only the attackers of the same player, so a creature is
    /// alone while another one attacks another player (wrong, CR 506.5).
    AloneCountsOneDefender,
    /// A creature that attacks a planeswalker or a battle is never alone (wrong, CR 506.5).
    AloneOnlyAtAPlayer,
    /// The test holds for any attacker, so a creature attacking beside another
    /// one at the same player is still alone (CR 506.5).
    AloneIgnoresOthers,
    /// The enchanted creature's test reads the Aura's own slot, so the host
    /// is never alone and a lone attacker can be blocked (CR 506.5, 303.4).
    HostAloneReadsSource,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::AloneCountsOneDefender, "alone-counts-one-defender"),
    (M::AloneOnlyAtAPlayer, "alone-only-at-a-player"),
    (M::AloneIgnoresOthers, "alone-ignores-others"),
    (M::HostAloneReadsSource, "host-alone-reads-source"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AloneCountsOneDefender,
        &["506.5"],
        &[
            "a-creature-is-not-attacking-alone-while-another-attacks-another-player",
            "an-enchanted-creature-is-not-attacking-alone-while-another-attacks-another-player",
        ],
    ),
    (
        M::AloneOnlyAtAPlayer,
        &["506.5"],
        &["a-creature-attacking-a-planeswalker-alone-is-attacking-alone"],
    ),
    (
        M::AloneIgnoresOthers,
        &["506.5"],
        &["a-creature-attacking-beside-another-at-the-same-player-is-not-alone"],
    ),
    (
        M::HostAloneReadsSource,
        &["506.5"],
        &["an-enchanted-creature-attacking-alone-is-not-blocked"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AloneCountsOneDefender, "gx-core::control::combat::checks"),
    (M::AloneOnlyAtAPlayer, "gx-core::control::combat::checks"),
    (M::AloneIgnoresOthers, "gx-core::control::combat::checks"),
    (M::HostAloneReadsSource, "gx-core::control::combat::checks"),
];
