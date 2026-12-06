//! `gx-scenario::run::engine::mutant::eng_dmg_group`: the engine point for the
//! object a damage trigger's "that creature" names (CR 603.2, 120.3). A variant
//! is a one-line wrong branch behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    EngDmgGroup;
    /// A damage row's event group names the other side of the damage: the
    /// source for a row about the recipient and the recipient for a row about
    /// the source (CR 603.2, 510.3a broken).
    DamageGroupOtherSide,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::DamageGroupOtherSide, "damage-group-other-side")];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::DamageGroupOtherSide,
    &["603.2", "510.3a"],
    &[
        "a-damage-trigger-reads-the-creature-that-dealt-it",
        "a-dealt-damage-trigger-reads-the-creature-that-was-hit",
    ],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::DamageGroupOtherSide, "gx-core::trigger::dmgtrig")];
