// group: BlockedByEffect + HOMES + SCOPED + POINTS
//! Engine points: "can't be blocked by" from a resolving effect (CR 509.1b,
//! 611.2a, 611.2c), each a one-line wrong branch in
//! `gx-core::control::combat::checks` behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    BlockedByEffect;
    /// An effect's record adds no blocker restriction at all (CR 509.1b).
    Ignored,
    /// The restriction covers every attacker, not the creature the effect
    /// named (CR 611.2c).
    OnEveryone,
    /// The blockers are read as printed, not as they stand at the declaration
    /// of blockers (CR 509.1b).
    FrozenBlockers,
    /// A rule over a live set of attackers bars nobody (CR 611.2c).
    LiveSetIgnored,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::Ignored, "blocked-by-effect-ignored"),
    (M::OnEveryone, "blocked-by-effect-on-everyone"),
    (M::FrozenBlockers, "blocked-by-effect-frozen-blockers"),
    (M::LiveSetIgnored, "live-blocked-by-ignored"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::Ignored,
        &["509.1b"],
        &["a-real-attack-trigger-bars-small-blockers-from-its-target"],
    ),
    (
        M::OnEveryone,
        &["509.1b"],
        &[
            "a-real-attack-trigger-bars-small-blockers-from-its-target",
            "a-real-ability-shields-each-of-its-targets-from-blockers-without-haste",
            "a-real-ability-shields-its-source-and-its-target-from-ground-blockers",
        ],
    ),
    (
        M::FrozenBlockers,
        &["509.1b"],
        &["a-blocker-that-grew-past-the-filter-may-block-the-barred-creature"],
    ),
    (
        M::LiveSetIgnored,
        &["509.1b"],
        &[
            "a-real-spell-lets-only-black-creatures-block-black-ones-this-turn",
            "a-real-attack-of-three-lets-no-token-creature-block",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::Ignored, "gx-core::control::combat::checks"),
    (M::OnEveryone, "gx-core::control::combat::checks"),
    (M::FrozenBlockers, "gx-core::control::combat::checks"),
    (M::LiveSetIgnored, "gx-core::control::combat::checks"),
];
