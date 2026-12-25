// group: EngGoneAbility + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_gone_ability`: engine points for an ability that left the stack without
//! resolving (`gx-core::act::lki::group`; CR 608.2h). A variant is a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    EngGoneAbility;
    /// Nothing is known of a countered ability, so a second ward asks its controller for no payment (wrong, CR
    /// 118.12a, 608.2h, 702.21a).
    GoneAbilityUnknown,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::GoneAbilityUnknown, "gone-ability-unknown")];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::GoneAbilityUnknown,
    &["702.21a", "118.12a"],
    &[
        "a-second-ward-trigger-still-asks-after-the-first-countered-the-ability",
        "a-second-ward-trigger-still-asks-after-the-first-countered-a-triggered-ability",
    ],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::GoneAbilityUnknown, "gx-core::act::lki")];
