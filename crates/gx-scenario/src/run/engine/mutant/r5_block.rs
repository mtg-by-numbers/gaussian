//! `gx-scenario::run::engine::mutant::r5_block`: engine points for block
//! triggers (CR 509.3a, 509.3c, 509.3f). A variant is a one-line wrong branch
//! in the engine behind `gx_state::mutant::on("name")`; `CoreEngine` turns the
//! `POINTS` name on for each engine call (docs/hld/16-scenarios.md, "Engine
//! points"). Compiled in a debug build only.

group! {
    R5Block;
    /// Only the first blocker of an attacker triggers a "blocks" watcher, so
    /// an attacker blocked by two creatures is one block event, not two (CR
    /// 509.3a broken).
    BlockTriggerFirstBlockerOnly,
    /// The declaration of blockers names an attacker once for each blocker it
    /// has, so a "becomes blocked" trigger fires once per blocker (CR 509.3c
    /// broken).
    BlockedFiresPerBlocker,
    /// A block trigger's filter reads the attacker, not the creature that
    /// blocks (CR 509.3f broken).
    BlockFilterReadsTheAttacker,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (
        M::BlockTriggerFirstBlockerOnly,
        "block-trigger-first-blocker-only",
    ),
    (M::BlockedFiresPerBlocker, "blocked-fires-per-blocker"),
    (M::BlockFilterReadsTheAttacker, "block-filter-reads-the-attacker"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::BlockTriggerFirstBlockerOnly,
        &["509.3a"],
        &["every-blocker-of-an-attacker-triggers-a-block-watcher"],
    ),
    (
        M::BlockedFiresPerBlocker,
        &["509.3c"],
        &["a-blocked-trigger-fires-once-however-many-blockers"],
    ),
    (
        M::BlockFilterReadsTheAttacker,
        &["509.3f"],
        &["a-block-trigger-filter-reads-the-blocker-at-the-declaration"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::BlockTriggerFirstBlockerOnly, "gx-core::trigger"),
    (M::BlockedFiresPerBlocker, "gx-core::control::combat"),
    (M::BlockFilterReadsTheAttacker, "gx-core::trigger"),
];
