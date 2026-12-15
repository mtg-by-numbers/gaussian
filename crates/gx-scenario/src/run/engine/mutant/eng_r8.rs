//! `gx-scenario::run::engine::mutant::eng_r8`: engine points for the rules
//! chunk r8's engine fixes (CR 701.24c, 509.3d, 701.58c). A variant is a one-line
//! wrong branch behind `gx_state::mutant::on("name")`; `CoreEngine` turns the
//! `POINTS` name on for each engine call (docs/hld/16-scenarios.md, "Engine
//! points"). Compiled in a debug build only.

group! {
    EngR8;
    /// A spell that shuffles itself into its owner's library and is exiled
    /// instead leaves that library unshuffled (CR 701.24c).
    ShuffleSkippedWhenRedirected,
    /// "Becomes blocked by a creature" fires for the first creature that
    /// blocks the attacker only (CR 509.3d).
    BlockedByFirstBlockerOnly,
    /// "Becomes blocked by a creature" ignores a creature an effect puts onto
    /// the block (CR 509.3d).
    BlockedBySkipsEntered,
    /// A cloaked card with morph turns up by its morph cost only, never the
    /// cloak's way by its mana cost (CR 701.58c).
    CloakedMorphManaWayUnoffered,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (
        M::ShuffleSkippedWhenRedirected,
        "shuffle-skipped-when-redirected",
    ),
    (M::BlockedByFirstBlockerOnly, "blocked-by-first-blocker-only"),
    (M::BlockedBySkipsEntered, "blocked-by-skips-entered"),
    (
        M::CloakedMorphManaWayUnoffered,
        "cloaked-morph-mana-way-unoffered",
    ),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ShuffleSkippedWhenRedirected,
        &["701.24c"],
        &["a-redirected-card-still-shuffles-the-library"],
    ),
    (
        M::BlockedByFirstBlockerOnly,
        &["509.3d"],
        &[
            "becomes-blocked-by-a-creature-triggers-once-per-blocker",
            "a-real-creature-becomes-blocked-by-a-creature-triggers-per-blocker",
        ],
    ),
    (
        M::BlockedBySkipsEntered,
        &["509.3d"],
        &["a-creature-put-onto-the-block-triggers-becomes-blocked-by"],
    ),
    (
        M::CloakedMorphManaWayUnoffered,
        &["701.58c"],
        &["a-cloaked-card-with-morph-turns-up-either-way"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ShuffleSkippedWhenRedirected, "gx-core::exec::zone_move"),
    (M::BlockedByFirstBlockerOnly, "gx-core::trigger::program"),
    (M::BlockedBySkipsEntered, "gx-core::trigger::program"),
    (M::CloakedMorphManaWayUnoffered, "gx-core::control::special"),
];
