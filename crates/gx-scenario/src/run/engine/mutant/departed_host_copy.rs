// group: DepartedHostCopy + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::departed_host_copy`: engine point for an
//! attachment whose trigger reads its host after both left the battlefield together
//! (`gx-core::act::lki::read`; CR 608.2h). A variant is a one-line wrong branch in
//! `gx-core` behind `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS`
//! name on for each engine call (docs/hld/16-scenarios.md, "Engine points").
//! Compiled in a debug build only.

group! {
    DepartedHostCopy;
    /// A departed source's last-known host is dropped when that host has also
    /// left the battlefield, so no copy token is made (wrong, CR 608.2h).
    DepartedHostRefLost,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::DepartedHostRefLost, "departed-host-ref-lost")];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::DepartedHostRefLost,
    &["608.2h"],
    &[
        "a-real-aura-copy-trigger-copies-a-creature-returned-with-it",
        "a-real-aura-copy-trigger-copies-a-creature-returned-after-it",
        "a-real-aura-copy-trigger-copies-a-creature-destroyed-with-it",
        "a-real-equipment-copy-trigger-copies-a-creature-destroyed-with-it",
        "a-real-aura-copy-trigger-copies-a-face-down-creature-returned-with-it",
        "a-real-aura-copy-trigger-copies-a-changed-host-returned-with-it",
        "a-real-aura-copy-trigger-copies-the-old-creature-after-it-returns",
    ],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::DepartedHostRefLost, "gx-core::act")];
