// group: EngCopyException + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_copy_exception`: engine points for
//! the copy exceptions that change types and supertypes (CR 707.9b). A
//! variant is a one-line wrong branch behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    EngCopyException;
    /// The card types a copy exception adds are dropped: an artifact that was
    /// to become a creature stays a plain artifact (CR 707.9b, 205.1b).
    CopyExceptionTypeDropped,
    /// The supertypes a copy exception removes are kept: a copy that "isn't
    /// legendary" is legendary, so the legend rule applies (CR 707.9b, 704.5j).
    LegendaryKeptByCopyException,
    /// The name a copy exception gives is dropped: the copy keeps the copied
    /// name, so two legendary permanents share one and the legend rule applies
    /// (CR 707.9b, 201.2, 704.5j).
    CopyExceptionNameDropped,
    /// A copy effect's modifications and exceptions are not applied at all: the
    /// token is a plain copy of what it copied (CR 707.9).
    CopyExceptionsNotApplied,
    /// A conditional exception holds whatever the copy would be, so an
    /// animated land's copy gets what only a creature's copy should
    /// (CR 707.9f).
    CopyConditionIgnored,
    /// A conditional exception is judged before the same effect's other
    /// changes (a type it adds), not on the copy they make (CR 707.9f).
    CopyConditionBeforeTypes,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CopyExceptionTypeDropped, "copy-exception-type-dropped"),
    (M::LegendaryKeptByCopyException, "copy-exception-legend-kept"),
    (M::CopyExceptionNameDropped, "copy-exception-name-dropped"),
    (M::CopyExceptionsNotApplied, "copy-exceptions-not-applied"),
    (M::CopyConditionIgnored, "copy-exception-condition-ignored"),
    (M::CopyConditionBeforeTypes, "copy-exception-condition-before-types"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CopyExceptionTypeDropped,
        &["707.9b"],
        &["a-token-copy-with-an-added-type-is-a-creature-and-keeps-its-ability"],
    ),
    (
        M::LegendaryKeptByCopyException,
        &["707.9b"],
        &["two-token-copies-that-are-not-legendary-both-stay"],
    ),
    (
        M::CopyExceptionNameDropped,
        &["707.9b"],
        &["a-token-copy-with-another-name-is-no-duplicate-legend"],
    ),
    (
        M::CopyExceptionsNotApplied,
        &["707.9"],
        &["a-copy-effect-with-several-exceptions-gives-the-copy-all-of-them"],
    ),
    (
        M::CopyConditionIgnored,
        &["707.9f"],
        &["a-conditional-copy-exception-judges-the-copy-not-the-animated-original"],
    ),
    (
        M::CopyConditionBeforeTypes,
        &["707.9f"],
        &["a-conditional-copy-exception-counts-the-type-the-same-effect-adds"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CopyExceptionTypeDropped, "gx-view::chars"),
    (M::LegendaryKeptByCopyException, "gx-view::chars"),
    (M::CopyExceptionNameDropped, "gx-view::chars"),
    (M::CopyExceptionsNotApplied, "gx-view::chars"),
    (M::CopyConditionIgnored, "gx-view::chars"),
    (M::CopyConditionBeforeTypes, "gx-view::chars"),
];
