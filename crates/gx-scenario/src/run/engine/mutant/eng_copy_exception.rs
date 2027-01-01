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
    /// An ability a copy exception gives is dropped: the copy has only those of what it copied
    /// (wrong, CR 707.9a).
    CopyExceptionAbilityDropped,
    /// An ability a copy exception gave is not copied from the copy (wrong, CR 707.9a).
    CopyExceptionAbilityLostOnRecopy,
    /// "It loses all other card types" and "it's a Zombie" leave the copied types (wrong, CR 707.9b, 205.1a).
    CopyExceptionOtherTypesKept,
    /// The supertypes a copy exception adds are dropped (wrong, CR 707.9b, 205.4).
    CopyExceptionSupertypeNotAdded,
    /// A permanent that becomes a copy has none of the exceptions of the effect (wrong, CR 707.9).
    BecomeCopyExceptionsDropped,
    /// A copy of a spell has none of its exceptions (wrong, CR 707.9, 707.10).
    CopiedSpellExceptionDropped,
    /// The patch a stack copy holds is read as a part of the row of a spell that left the stack, so that spell
    /// is not found and no copy is made (wrong, CR 608.2h, 707.10).
    CopyRowReadWithPatch,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CopyExceptionTypeDropped, "copy-exception-type-dropped"),
    (M::LegendaryKeptByCopyException, "copy-exception-legend-kept"),
    (M::CopyExceptionNameDropped, "copy-exception-name-dropped"),
    (M::CopyExceptionsNotApplied, "copy-exceptions-not-applied"),
    (M::CopyConditionIgnored, "copy-exception-condition-ignored"),
    (M::CopyConditionBeforeTypes, "copy-exception-condition-before-types"),
    (M::CopyExceptionAbilityDropped, "copy-exception-ability-dropped"),
    (M::CopyExceptionAbilityLostOnRecopy, "copy-exception-ability-lost-on-recopy"),
    (M::CopyExceptionOtherTypesKept, "copy-exception-other-types-kept"),
    (M::CopyExceptionSupertypeNotAdded, "copy-exception-supertype-not-added"),
    (M::BecomeCopyExceptionsDropped, "become-copy-exceptions-dropped"),
    (M::CopiedSpellExceptionDropped, "copied-spell-exception-dropped"),
    (M::CopyRowReadWithPatch, "copy-row-read-with-patch"),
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
    (
        M::CopyExceptionAbilityDropped,
        &["707.9a", "613.2c"],
        &[
            "a-real-copy-with-an-ability-of-its-exception-is-sacrificed-as-it-is-a-target",
            "a-real-creature-that-entered-as-a-copy-destroys-one-of-the-same-name",
            "a-real-effect-that-takes-all-abilities-takes-the-one-of-a-copy-exception",
            "a-real-permanent-that-becomes-a-copy-of-a-copy-has-the-ability-of-its-exception",
            "a-real-token-copy-fights-as-it-enters-by-the-ability-of-its-exception",
            "a-real-token-copy-has-the-ability-of-its-exception-and-so-has-a-copy-of-it",
        ],
    ),
    (
        M::CopyExceptionAbilityLostOnRecopy,
        &["707.9a"],
        &[
            "a-real-permanent-that-becomes-a-copy-of-a-copy-has-the-ability-of-its-exception",
            "a-real-token-copy-has-the-ability-of-its-exception-and-so-has-a-copy-of-it",
        ],
    ),
    (
        M::CopyExceptionOtherTypesKept,
        &["707.9b"],
        &[
            "a-real-artifact-that-entered-as-a-copy-of-a-creature-loses-that-type",
            "a-real-token-copy-that-is-a-frog-has-no-other-creature-type",
        ],
    ),
    (
        M::CopyExceptionSupertypeNotAdded,
        &["704.5j"],
        &["a-real-copy-that-is-legendary-and-keeps-its-name-meets-the-legend-rule"],
    ),
    (
        M::BecomeCopyExceptionsDropped,
        &["707.9a"],
        &[
            "a-real-creature-that-becomes-a-copy-keeps-the-ability-that-made-it",
            "a-real-creature-that-pays-to-become-a-copy-has-the-whole-ability-again",
        ],
    ),
    (
        M::CopiedSpellExceptionDropped,
        &["702.16b", "707.10", "707.9b"],
        &[
            "a-copy-of-a-real-spell-copy-with-an-exception-has-the-exception",
            "a-real-copied-artifact-spell-is-not-legendary",
            "a-real-copied-creature-spell-is-a-spirit-with-another-size",
            "a-real-copied-creature-spell-is-not-legendary-as-a-token-and-as-a-copy-of-it",
            "a-real-copy-of-a-kicked-creature-spell-is-an-artifact-too-and-was-kicked",
            "a-real-copy-with-an-exception-is-made-of-a-spell-that-was-countered",
            "a-real-creature-spell-as-big-as-its-copier-is-copied-and-is-not-legendary",
            "a-real-second-spell-of-a-turn-is-copied-except-it-is-not-legendary",
            "a-real-spell-copy-that-is-red-cannot-target-a-creature-with-protection-from-red",
        ],
    ),
    (
        M::CopyRowReadWithPatch,
        &["707.10"],
        &["a-real-copy-with-an-exception-is-made-of-a-spell-that-was-countered"],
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
    (M::CopyExceptionAbilityDropped, "gx-view::chars"),
    (M::CopyExceptionAbilityLostOnRecopy, "gx-view::chars"),
    (M::CopyExceptionOtherTypesKept, "gx-view::chars"),
    (M::CopyExceptionSupertypeNotAdded, "gx-view::chars"),
    (M::BecomeCopyExceptionsDropped, "gx-core::exec::effect::copied"),
    (M::CopiedSpellExceptionDropped, "gx-core::exec::copy_original"),
    (M::CopyRowReadWithPatch, "gx-core::exec::copy_original"),
];
