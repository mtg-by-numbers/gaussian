//! `gx-scenario::run::engine::mutant::eng_lki_host`: the engine point for an
//! Aura that leaves the battlefield in the same event as its host (CR 400.7f,
//! first sentence). A variant is a one-line wrong branch behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    EngLkiHost;
    /// An Aura that left in the same event as its host finds no new object
    /// for itself: its last-known row still names the host, and the trigger
    /// that reads the card it became reads nothing (CR 400.7f broken).
    AuraLostWithHost,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::AuraLostWithHost, "aura-lost-with-host")];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::AuraLostWithHost,
    &["400.7f"],
    &["an-aura-trigger-finds-its-new-object-when-the-host-leaves-with-it"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::AuraLostWithHost, "gx-core::act::lki::read")];
