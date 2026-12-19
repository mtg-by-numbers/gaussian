//! `gx-scenario::run::engine::mutant::cr_613_stamp_attach`: engine point for CR 613.7e (attaching restamps an Aura, Equipment or Fortification). A variant is a
//! one-line wrong branch in `gx-state` behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    Cr613StampAttach;
    /// An attachment keeps its old timestamp when it becomes attached (CR 613.7e).
    AttachKeepsTimestamp,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::AttachKeepsTimestamp, "attach-keeps-timestamp"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AttachKeepsTimestamp,
        &["613.7e"],
        &["re-attaching-an-equipment-restamps-it"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AttachKeepsTimestamp, "gx-state::event::emit::attach"),
];
