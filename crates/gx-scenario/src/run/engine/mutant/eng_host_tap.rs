// group: EngHostTap + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_host_tap`: the engine points for
//! "tap enchanted creature" as a cost and "activate only if enchanted creature
//! is untapped" (CR 602.2b, 602.5b, 701.26a). Each is a one-line wrong branch
//! behind `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name
//! on for each engine call (docs/hld/16-scenarios.md, "Engine points").
//! Compiled in a debug build only.

group! {
    EngHostTap;
    /// The enchanted permanent's tapped state is never read, by the activation
    /// test or the tap cost, so the ability is offered with its host tapped
    /// (CR 701.26a, 602.5).
    HostUntappedIgnored,
    /// The cost taps the ability's source instead of the creature it is
    /// attached to (CR 701.26a, 602.2b).
    TapHostCostTapsSource,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::HostUntappedIgnored, "host-untapped-ignored"),
    (M::TapHostCostTapsSource, "tap-host-cost-taps-source"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::HostUntappedIgnored,
        &["701.26a"],
        &["a-real-aura-is-not-offered-while-its-host-is-tapped"],
    ),
    (
        M::TapHostCostTapsSource,
        &["602.2b", "701.26a"],
        &["a-real-aura-taps-its-host-as-a-cost"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::HostUntappedIgnored,
        "gx-core::control::activate::costs::taphost",
    ),
    (
        M::TapHostCostTapsSource,
        "gx-core::control::activate::costs::taphost",
    ),
];
