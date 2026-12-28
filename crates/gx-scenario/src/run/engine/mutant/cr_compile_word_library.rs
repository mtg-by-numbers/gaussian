// group: CrCompileWordLibrary + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_compile_word_library`: the wrong compiles
//! of cards put into a library together (CR 401.4): a word of targeted cards,
//! and one player's hand or graveyard moved as a set a later count reads. A
//! variant is a one-line wrong branch in `gx-compile` behind `toggle::on("name")`,
//! turned on while the scenario's `oracle` card table is built ([`toggle`]
//! names it).

group! {
    CrCompileWordLibrary;
    /// Targeted cards put on a library together stay in the order of their
    /// targets: the owner is not asked to arrange them (wrong, CR 401.4).
    TargetWordLibraryNoOrder,
    /// One player's hand put on a library end together, as a set a later
    /// "that many" reads, stays in the order it was collected in: the owner
    /// is not asked to arrange it (wrong, CR 401.4).
    LibrarySetNoOrder,
    /// Permanents put into one library position by one effect move one by one
    /// and no owner arranges them (wrong, CR 401.4).
    LibraryOwnersUnasked,
    /// The place counted from the top at which cards are arranged counts the arranged cards too (wrong, CR 401.4).
    LibraryPlaceCountsTheArranged,
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::TargetWordLibraryNoOrder,
        &["401.4"],
        &[
            "targeted-cards-put-on-top-together-are-ordered-by-their-owner",
            "target-players-graveyard-cards-put-on-top-in-any-order-are-ordered-by-the-caster",
        ],
    ),
    (
        M::LibrarySetNoOrder,
        &["401.4"],
        &["a-hand-put-on-the-bottom-together-is-ordered-by-its-owner"],
    ),
    (
        M::LibraryOwnersUnasked,
        &["401.4"],
        &[
            "two-targeted-lands-put-on-top-together-are-ordered-by-their-owner",
            "all-creatures-put-on-the-bottom-are-ordered-by-each-owner",
            "two-real-permanents-of-one-owner-put-third-from-the-top-are-ordered-by-their-owner",
        ],
    ),
    (
        M::LibraryPlaceCountsTheArranged,
        &["401.4"],
        &["three-real-permanents-put-beneath-a-library-of-one-card-are-ordered-by-their-owner"],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::TargetWordLibraryNoOrder,
        "gx-compile::routine::word_library",
    ),
    (M::LibrarySetNoOrder, "gx-compile::routine::put_from_hand"),
    (M::LibraryOwnersUnasked, "gx-compile::routine::word_library"),
    (
        M::LibraryPlaceCountsTheArranged,
        "gx-compile::routine::word_library",
    ),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::TargetWordLibraryNoOrder => "target-word-library-no-order",
        M::LibrarySetNoOrder => "library-set-no-order",
        M::LibraryOwnersUnasked => "library-owners-unasked",
        M::LibraryPlaceCountsTheArranged => "library-place-counts-the-arranged",
    }
}
