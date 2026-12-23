// group: OneOfEach + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::one_of_each`: engine points for "instead create one of
//! each" of several tokens (`gx-core::replace::each_token`; CR 614.1a, 614.5, 616.1). A variant
//! is a one-line wrong branch in `gx-core` behind `gx_state::mutant::on("name")`; `CoreEngine`
//! turns the `POINTS` name on for each engine call (docs/hld/16-scenarios.md, "Engine points").
//! Compiled in a debug build only.

group! {
    OneOfEach;
    /// Each face added counts the tokens the faces before it added: four for one (wrong, CR 614.5).
    CountsItsOwnTokens,
    /// The effect is asked about although no other effect applies (wrong, CR 616.1).
    AskedAlone,
    /// Each token takes the effect by itself: the order is asked for each, and an effect used on
    /// one token is used again on another of the same event (wrong, CR 614.5, 616.1).
    TakenForEachToken,
    /// The effect takes the whole event before an effect that meets a later token is ordered against
    /// it (wrong, CR 616.1).
    GoesFirst,
    /// An effect that adds a token to the event is used up only for the token it was taken at, so
    /// it is asked again once another token comes first (wrong, CR 614.5).
    UsedOnFirstTokenOnly,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CountsItsOwnTokens, "one-of-each-counts-its-own"),
    (M::AskedAlone, "one-of-each-asked-alone"),
    (M::TakenForEachToken, "one-of-each-for-each-token"),
    (M::GoesFirst, "one-of-each-goes-first"),
    (M::UsedOnFirstTokenOnly, "one-of-each-first-token-counts"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CountsItsOwnTokens,
        &["614.5"],
        &[
            "a-real-one-of-each-token-replacement-alone-asks-nothing",
            "two-real-one-of-each-token-replacements-of-one-kind-ask-nothing",
        ],
    ),
    (
        M::AskedAlone,
        &["614.5"],
        &["a-real-one-of-each-token-replacement-alone-asks-nothing"],
    ),
    (
        M::TakenForEachToken,
        &["614.5"],
        &[
            "a-real-one-of-each-token-replacement-chosen-before-a-doubler",
            "a-real-one-of-each-replacement-is-used-once-for-the-whole-event",
        ],
    ),
    (
        M::GoesFirst,
        &["614.5"],
        &["a-real-one-of-each-replacement-is-used-once-for-the-whole-event"],
    ),
    (
        M::UsedOnFirstTokenOnly,
        &["614.5"],
        &[
            "a-real-extra-food-between-two-one-of-each-replacements-is-added-once",
            "real-extra-creature-tokens-between-two-one-of-each-replacements-are-added-once",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CountsItsOwnTokens, "gx-core::replace"),
    (M::AskedAlone, "gx-core::replace"),
    (M::TakenForEachToken, "gx-core::replace"),
    (M::GoesFirst, "gx-core::replace"),
    (M::UsedOnFirstTokenOnly, "gx-core::replace"),
];
