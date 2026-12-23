// group: CreationOrder + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::creation_order`: engine points for the order of the effects
//! on a creation of tokens (`gx-core::replace::creation`; CR 616.1, 616.1f). A variant is a one-line wrong branch
//! in `gx-core` behind `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    CreationOrder;
    /// The effects on a creation are found and used token by token (wrong, CR 616.1, 616.1f).
    EffectsPerToken,
    /// Another effect's "enters tapped" is ordered with the effects on the creation (wrong, CR
    /// 616.1g).
    EntryOrderedWithCreation,
    /// The first token made in place of a death or of damage is settled before the next one is known
    /// (wrong, CR 614.5, 700.1).
    DeathTokenSettledAlone,
    /// Tokens made in place of deaths keep the order of the deaths, whoever creates them (wrong, CR
    /// 616.1, 101.4).
    TokensNotInTurnOrder,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::EffectsPerToken, "creation-effects-per-token"),
    (M::EntryOrderedWithCreation, "entry-ordered-with-creation"),
    (M::DeathTokenSettledAlone, "death-token-settled-alone"),
    (M::TokensNotInTurnOrder, "tokens-not-in-turn-order"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::EffectsPerToken,
        &["616.1", "616.1f"],
        &[
            "a-real-many-more-tokens-chosen-before-an-extra-token-of-another-kind",
            "a-real-extra-token-of-another-kind-chosen-before-many-more-tokens",
            "a-real-many-more-tokens-count-every-token-after-a-doubler",
        ],
    ),
    (
        M::EntryOrderedWithCreation,
        &["616.1g"],
        &[
            "a-real-added-creature-token-is-tapped-by-the-replacement-that-taps-the-others",
            "a-real-added-token-is-not-tapped-by-a-replacement-that-taps-only-the-others",
        ],
    ),
    (
        M::DeathTokenSettledAlone,
        &["614.5"],
        &[
            "real-tokens-for-two-deaths-are-both-counted-by-that-many",
            "real-tokens-for-three-deaths-are-all-counted-by-that-many",
            "real-tokens-for-two-deaths-are-both-changed-by-one-choice",
            "real-tokens-for-damage-prevented-to-three-players-are-all-counted-by-that-many",
        ],
    ),
    (
        M::TokensNotInTurnOrder,
        &["616.1", "101.4"],
        &["real-tokens-for-deaths-of-two-players-are-asked-about-in-turn-order"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::EffectsPerToken, "gx-core::replace"),
    (M::EntryOrderedWithCreation, "gx-core::replace"),
    (M::DeathTokenSettledAlone, "gx-core::replace"),
    (M::TokensNotInTurnOrder, "gx-core::replace"),
];
