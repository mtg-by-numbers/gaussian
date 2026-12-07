//! `gx-scenario::run::engine::mutant::eng_world`: engine points for the world
//! rule (CR 704.5k, 205.4f). A variant is a one-line wrong branch in
//! `gx-view::sba_cand::world` behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build
//! only. To add one: a variant, a `POINTS` row, a `SCOPED` row, a `HOMES` row
//! and the `on(..)` call site.

group! {
    EngWorld;
    /// No world permanent is put into a graveyard: the rule never acts
    /// (CR 704.5k).
    RuleKeepsAll,
    /// The newest world permanent goes and the older ones stay, the rule
    /// read backwards (CR 704.5k).
    RuleKeepsOldest,
    /// A world permanent alone is put into its owner's graveyard too
    /// (wrong, CR 704.5k: the rule needs two or more).
    RuleRemovesLone,
    /// The world supertype is not read, so no permanent is subject to the
    /// rule (CR 205.4f).
    SupertypeIgnored,
    /// A permanent that gained the world supertype from an effect is ranked
    /// by its zone-entry timestamp, not the effect's (wrong, CR 704.5k, 613.7).
    GrantedRanksByEntry,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::RuleKeepsAll, "world-rule-keeps-all"),
    (M::RuleKeepsOldest, "world-rule-keeps-oldest"),
    (M::RuleRemovesLone, "world-rule-removes-lone"),
    (M::SupertypeIgnored, "world-supertype-ignored"),
    (M::GrantedRanksByEntry, "world-granted-ranks-by-entry"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::RuleKeepsAll,
        &["704.5k"],
        &[
            "the-older-world-permanent-goes",
            "a-world-token-is-the-newest",
        ],
    ),
    (
        M::RuleKeepsOldest,
        &["704.5k"],
        &[
            "the-older-world-permanent-goes",
            "a-world-token-is-the-newest",
        ],
    ),
    (
        M::RuleRemovesLone,
        &["704.5k"],
        &["a-lone-world-permanent-stays"],
    ),
    (
        M::SupertypeIgnored,
        &["205.4f"],
        &[
            "the-older-world-permanent-goes",
            "a-world-token-is-the-newest",
        ],
    ),
    (
        M::GrantedRanksByEntry,
        &["704.5k"],
        &[
            "a-granted-world-is-ranked-by-its-effect",
            "a-later-grant-outranks-an-earlier-grant",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::RuleKeepsAll, "gx-view::sba_cand::world"),
    (M::RuleKeepsOldest, "gx-view::sba_cand::world"),
    (M::RuleRemovesLone, "gx-view::sba_cand::world"),
    (M::SupertypeIgnored, "gx-view::sba_cand::world"),
    (M::GrantedRanksByEntry, "gx-view::sba_cand::world"),
];
