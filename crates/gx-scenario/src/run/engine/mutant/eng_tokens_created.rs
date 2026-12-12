// group: EngTokensCreated + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_tokens_created`: the engine points
//! for the this-turn tokens-created tally (CR 111.2, 500.4). A variant is a
//! one-line wrong branch in `gx-core` behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build
//! only.

group! {
    EngTokensCreated;
    /// A copy of a permanent spell that becomes a token as it resolves counts
    /// as a token created (CR 608.3f, 707.10f).
    TokensCreatedCountsSpellCopies,
    /// Only the first token a seat creates in a batch of moves counts; the
    /// tokens after it in the same batch do not (CR 111.2).
    TokensCreatedFirstOfABatch,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (
        M::TokensCreatedCountsSpellCopies,
        "tokens-created-counts-spell-copies",
    ),
    (
        M::TokensCreatedFirstOfABatch,
        "tokens-created-first-of-a-batch",
    ),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::TokensCreatedCountsSpellCopies,
        &["707.10f"],
        &["a-resolved-spell-copy-is-no-token-created"],
    ),
    (
        M::TokensCreatedFirstOfABatch,
        &["500.4"],
        &["two-tokens-from-one-instruction-make-two-on-the-reader"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TokensCreatedCountsSpellCopies, "gx-core::act::tally"),
    (M::TokensCreatedFirstOfABatch, "gx-core::act::tally"),
];
