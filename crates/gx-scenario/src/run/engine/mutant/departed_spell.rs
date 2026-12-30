// group: DepartedSpell + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::departed_spell`: the engine points for
//! the copy of a spell that left the stack before the ability that copies it
//! resolved (CR 608.2h, 707.10, 707.10c). A variant is a one-line wrong branch
//! behind `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name
//! on for each engine call (docs/hld/16-scenarios.md, "Engine points").

group! {
    DepartedSpell;
    /// A spell that left the stack is not copied: the copy op finds no spell
    /// and makes nothing (wrong, CR 608.2h).
    DepartedSpellCopiesNothing,
    /// The copy of a departed spell has X = 0, though the spell had been cast
    /// with X (wrong, CR 107.3, 707.10).
    DepartedSpellLosesX,
    /// A departed spell gets no copy for an object it could have targeted (wrong, CR 707.10d,
    /// 707.10e, 608.2h).
    CopyToOfDepartedSpellLost,
    /// The copy of an ability that left the stack has no source (wrong, CR 113.7a, 608.2h, 707.10).
    AbilityImageWithoutSource,
    /// The copy of an ability that left the stack does not know what its cost paid (wrong, CR 608.2h, 707.10).
    AbilityImageWithoutPaidObject,
    /// The image of an ability that left the stack does not hold the rows it names (wrong, CR 608.2h).
    AbilityImageHoldsNoRows,
    /// A source that left after its ability did is not known to that ability's image (wrong, CR 113.7a, 608.2h).
    AbilityImageForgetsALaterSource,
    /// A spell's held image does not hold its paid-cost LKI row, freeing it early (wrong, CR 707.10, 608.2h).
    SpellImageDropsPaidRow,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (
        M::DepartedSpellCopiesNothing,
        "departed-spell-copies-nothing",
    ),
    (M::DepartedSpellLosesX, "departed-spell-loses-x"),
    (
        M::CopyToOfDepartedSpellLost,
        "copy-to-of-a-departed-spell-lost",
    ),
    (M::AbilityImageWithoutSource, "ability-image-without-source"),
    (M::AbilityImageWithoutPaidObject, "ability-image-without-paid-object"),
    (M::AbilityImageHoldsNoRows, "ability-image-holds-no-rows"),
    (
        M::AbilityImageForgetsALaterSource,
        "ability-image-forgets-a-later-source",
    ),
    (M::SpellImageDropsPaidRow, "spell-image-drops-paid-row"),
];

/// No point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DepartedSpellCopiesNothing,
        &["707.10", "608.2h"],
        &[
            "a-spell-that-left-the-stack-is-copied-as-it-last-was",
            "a-real-casualty-spell-sacrificing-a-big-enough-creature-is-copied",
            "a-real-storm-spell-copies-once-per-spell-cast-before-it-by-any-player",
            "a-real-delayed-copy-trigger-copies-a-countered-spell",
        ],
    ),
    (
        M::DepartedSpellLosesX,
        &["707.10", "608.2h"],
        &["a-spell-that-left-the-stack-is-copied-as-it-last-was"],
    ),
    (
        M::CopyToOfDepartedSpellLost,
        &["707.10d", "707.10e", "608.2h"],
        &[
            "a-countered-spell-is-copied-for-each-other-creature-it-could-have-targeted",
            "a-spell-returned-to-hand-is-copied-with-the-one-target-the-ability-names",
            "a-countered-spell-whose-targets-were-one-creature-is-copied-by-its-caster",
            "a-spell-exiled-from-the-stack-is-copied-by-its-caster-for-each-other-golem",
        ],
    ),
    (
        M::AbilityImageWithoutSource,
        &["707.10", "608.2h"],
        &["a-real-countered-ability-is-copied-though-its-source-was-its-cost"],
    ),
    (
        M::AbilityImageWithoutPaidObject,
        &["707.10", "608.2h"],
        &["a-real-countered-ability-is-copied-with-the-card-its-cost-exiled"],
    ),
    (
        M::AbilityImageHoldsNoRows,
        &["707.10", "608.2h"],
        &["a-real-countered-ability-is-copied-with-the-card-its-cost-exiled"],
    ),
    (
        M::AbilityImageForgetsALaterSource,
        &["707.10", "608.2h"],
        &[
            "a-real-countered-ability-is-copied-after-its-source-died-too",
            "a-real-countered-ability-is-copied-after-its-source-left-with-its-owner",
        ],
    ),
    (
        M::SpellImageDropsPaidRow,
        &["707.10", "608.2h"],
        &[
            "a-real-sacrifice-spell-copy-from-held-image-keeps-sacrificed-colors",
            "a-real-sacrifice-spell-copy-from-held-image-keeps-sacrificed-subtypes",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::DepartedSpellCopiesNothing, "gx-core::exec::faces"),
    (M::DepartedSpellLosesX, "gx-state::event::emit::copies"),
    (
        M::CopyToOfDepartedSpellLost,
        "gx-core::control::resolve::copy_legal",
    ),
    (M::AbilityImageWithoutSource, "gx-state::event::emit::copies"),
    (M::AbilityImageWithoutPaidObject, "gx-state::event::emit::copies"),
    (M::AbilityImageHoldsNoRows, "gx-state::event::emit::triggers"),
    (
        M::AbilityImageForgetsALaterSource,
        "gx-state::event::emit::triggers",
    ),
    (
        M::SpellImageDropsPaidRow,
        "gx-state::event::emit::triggers",
    ),
];
