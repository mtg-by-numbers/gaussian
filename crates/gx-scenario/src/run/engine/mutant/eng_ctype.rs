//! `gx-scenario::run::engine::mutant::eng_ctype`: the engine point for a
//! creature type chosen as a spell or ability resolves (CR 608.2d, 607.2,
//! 205.3m; sb-run9). A variant is a one-line wrong branch behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    EngCtype;
    /// The creature type chosen as a spell or ability resolves goes into the
    /// routine's register only, never onto the resolving object, so "the
    /// chosen type" after it matches nothing (CR 607.2).
    ResolutionTypeUnkept,
    /// A creature type chosen as a spell or ability resolves is not written
    /// when its object already holds one, so a second choice by the same
    /// ability reads the first (CR 607.1c).
    ResolvingChoiceFirstSticks,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ResolutionTypeUnkept, "resolution-type-unkept"),
    (M::ResolvingChoiceFirstSticks, "resolving-choice-first-sticks"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ResolutionTypeUnkept,
        &["607.2"],
        &[
            "a-real-spell-destroys-the-creature-type-chosen-as-it-resolves",
            "a-real-ability-reads-the-creature-type-chosen-after-its-source-left",
        ],
    ),
    (
        M::ResolvingChoiceFirstSticks,
        &["607.1c"],
        &["an-ability-that-chooses-reads-only-its-own-choice"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ResolutionTypeUnkept, "gx-core::control::choose::chosen"),
    (M::ResolvingChoiceFirstSticks, "gx-core::control::choose::chosen"),
];
