//! `gx-scenario::run::engine::mutant::rules_scn_702_decayed`: engine points for
//! decayed (CR 702.147a). A variant is a one-line wrong branch in `gx-core`
//! behind `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name
//! on for each engine call (docs/hld/16-scenarios.md, "Engine points").
//! Compiled in a debug build only.

group! {
    Rules702Decayed;
    /// A creature with decayed may block (wrong, CR 702.147a).
    MayBlockWithDecay,
    /// An attacking creature with decayed makes no end-of-combat sacrifice
    /// trigger (wrong, CR 702.147a).
    NoSacrificeTrigger,
    /// Any attacking creature gets the decayed sacrifice trigger (wrong,
    /// CR 702.147a).
    AnyAttackerSacrificed,
    /// Decayed's sacrifice takes a creature another player controls (wrong,
    /// CR 701.21a).
    SacksStolen,
    /// The Ring's blocked creature is sacrificed only while the Ring's own
    /// controller controls it (wrong, CR 701.54c).
    RingSacrificeByItsController,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::MayBlockWithDecay, "decayed-can-block"),
    (M::NoSacrificeTrigger, "decayed-no-attack-trigger"),
    (M::AnyAttackerSacrificed, "decayed-any-attacker"),
    (M::SacksStolen, "decayed-sacks-stolen"),
    (
        M::RingSacrificeByItsController,
        "ring-sac-by-its-controller",
    ),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::MayBlockWithDecay,
        &["702.147", "702.147a"],
        &[
            "decayed-creature-cannot-block",
            "a-real-decayed-token-cannot-block",
        ],
    ),
    (
        M::NoSacrificeTrigger,
        &["702.147a"],
        &[
            "decayed-attacker-is-sacrificed-at-end-of-combat",
            "two-decayed-attackers-are-each-sacrificed-at-end-of-combat",
        ],
    ),
    (
        M::AnyAttackerSacrificed,
        &["702.147a"],
        &["a-decayed-creature-that-does-not-attack-is-not-sacrificed"],
    ),
    (
        M::SacksStolen,
        &["702.147a"],
        &[
            "a-real-decayed-creature-another-player-took-is-not-sacrificed",
            "a-real-decayed-token-another-player-took-is-not-sacrificed",
        ],
    ),
    (
        M::RingSacrificeByItsController,
        &["701.54c"],
        &["a-real-ring-sacrifice-takes-a-blocker-another-player-took"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::MayBlockWithDecay, "gx-core::control::combat::block"),
    (M::NoSacrificeTrigger, "gx-core::trigger::keyword"),
    (M::AnyAttackerSacrificed, "gx-core::trigger::keyword"),
    (M::SacksStolen, "gx-core::trigger::inherent"),
    (
        M::RingSacrificeByItsController,
        "gx-core::trigger::inherent",
    ),
];
