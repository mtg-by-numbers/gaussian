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
    /// A resolved permanent spell copy triggers as a created token (CR 608.3f).
    CreatesTokenTriggerHearsSpellCopies,
    /// A token-creation trigger ignores the creator seat (CR 111.2).
    CreatesTokenTriggerAnyPlayer,
    /// A per-token creation trigger fires once per batch (CR 603.2c).
    CreatesTokenTriggerOncePerBatch,
    /// A token-creation trigger skips its token filter (CR 603.2).
    CreatesTokenTriggerIgnoresFilter,
    /// "First time you create tokens each turn" fires on every batch (CR 603.2).
    FirstTokenCreatedCountsEveryBatch,
    /// "The Nth token you create each turn" compares the tally after the whole
    /// batch, so the first token of a batch that reaches N is missed (CR 111.2,
    /// 603.2).
    NthTokenCountsWholeBatch,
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
    (M::CreatesTokenTriggerHearsSpellCopies, "creates-token-trigger-hears-spell-copies"),
    (M::CreatesTokenTriggerAnyPlayer, "creates-token-trigger-any-player"),
    (M::CreatesTokenTriggerOncePerBatch, "creates-token-trigger-once-per-batch"),
    (M::CreatesTokenTriggerIgnoresFilter, "creates-token-trigger-ignores-filter"),
    (M::FirstTokenCreatedCountsEveryBatch, "first-token-created-counts-every-batch"),
    (M::NthTokenCountsWholeBatch, "nth-token-counts-whole-batch"),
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
    (M::CreatesTokenTriggerHearsSpellCopies, &["608.3f", "707.10f"], &["a-real-token-create-trigger-fires-per-token"]),
    (M::CreatesTokenTriggerAnyPlayer, &["608.3f"], &["a-real-token-create-trigger-fires-per-token"]),
    (M::CreatesTokenTriggerOncePerBatch, &["608.3f"], &["a-real-token-create-trigger-fires-per-token"]),
    (M::CreatesTokenTriggerIgnoresFilter, &["603.4"], &["a-real-filtered-token-create-trigger-checks-if"]),
    (M::FirstTokenCreatedCountsEveryBatch, &["603.2h"], &["a-real-first-token-creation-counts-turn-tally"]),
    (M::NthTokenCountsWholeBatch, &["111.2"], &["the-second-token-created-in-a-turn-triggers-once"]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TokensCreatedCountsSpellCopies, "gx-core::act::tally"),
    (M::TokensCreatedFirstOfABatch, "gx-core::act::tally"),
    (M::CreatesTokenTriggerHearsSpellCopies, "gx-core::trigger::program"),
    (M::CreatesTokenTriggerAnyPlayer, "gx-core::trigger::program"),
    (M::CreatesTokenTriggerOncePerBatch, "gx-core::trigger::program"),
    (M::CreatesTokenTriggerIgnoresFilter, "gx-core::trigger::program"),
    (M::FirstTokenCreatedCountsEveryBatch, "gx-core::trigger::cond::nth"),
    (M::NthTokenCountsWholeBatch, "gx-core::trigger::cond::nth"),
];
