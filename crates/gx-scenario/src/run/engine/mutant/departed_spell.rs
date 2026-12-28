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
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::DepartedSpellCopiesNothing, "gx-core::exec::faces"),
    (M::DepartedSpellLosesX, "gx-state::event::emit::copies"),
    (
        M::CopyToOfDepartedSpellLost,
        "gx-core::control::resolve::copy_legal",
    ),
];
