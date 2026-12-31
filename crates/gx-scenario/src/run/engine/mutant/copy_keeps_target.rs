// group: CopyKeepsTarget + HOMES + SCOPED + POINTS
//! Engine points: a copy's new targets (CR 707.10c, 115.7d), each a one-line
//! wrong branch in `gx-core::control::cast::resolving` behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    CopyKeepsTarget;
    /// The choice of new targets for a copy lists only the legal candidates,
    /// so a target that has become illegal cannot be left as it is (CR 707.10c,
    /// 115.7d broken).
    CopyTargetMustChange,
    /// The copy's kept target is offered at a later target of the same word
    /// even when the copy has chosen it for an earlier one, and the answer is
    /// then refused (CR 115.3, 115.7 broken).
    CopyKeptTargetMayRepeat,
    /// `DONE` at an "up to" place of a copy leaves a later place on the object an earlier one took
    /// (CR 115.3 broken).
    CopyDoneKeepsRepeat,
    /// The choice of new targets for a copy is posed though the one answer
    /// listed is the target the copy has, so there is nothing to choose
    /// (CR 707.10c broken).
    SoleTargetAsked,
    /// The choice of new targets asks a place that was left unchosen as the
    /// spell was cast, so the number of targets grows (CR 115.7d broken).
    NewTargetsAddOne,
    /// The choice of new targets asks for the division again (CR 115.7f
    /// broken).
    NewTargetsDivideAgain,
    /// A copied ability's new targets are compared with the ability on the stack, not with its
    /// source (CR 113.7, 707.10c broken).
    NewTargetReadsTheAbility,
    /// A target that the copy keeps is judged as one for the player who sits as far from the copy's
    /// controller, not for the player it was chosen for (CR 707.10c, 608.2b broken).
    CopiedTargetChangesItsPlayer,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CopyTargetMustChange, "copy-target-must-change"),
    (M::CopyKeptTargetMayRepeat, "copy-kept-target-may-repeat"),
    (M::CopyDoneKeepsRepeat, "copy-done-keeps-a-repeat"),
    (M::SoleTargetAsked, "copy-target-always-asked"),
    (M::NewTargetsAddOne, "new-targets-adds-one"),
    (M::NewTargetsDivideAgain, "new-targets-divides-again"),
    (M::NewTargetReadsTheAbility, "new-target-reads-the-ability"),
    (M::CopiedTargetChangesItsPlayer, "copied-target-changes-its-player"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CopyTargetMustChange,
        &["707.10c", "115.7d"],
        &["a-copys-target-that-became-illegal-may-be-kept"],
    ),
    (
        M::CopyKeptTargetMayRepeat,
        &["115.7"],
        &["a-divided-copys-kept-target-is-not-offered-after-it-was-chosen-again"],
    ),
    (
        M::CopyDoneKeepsRepeat,
        &["707.10c"],
        &[
            "a-real-copys-second-up-to-target-changes-when-the-first-takes-it",
            "a-real-copys-three-up-to-targets-stay-three-creatures",
            "a-real-copys-any-number-of-targets-names-no-creature-twice",
        ],
    ),
    (
        M::SoleTargetAsked,
        &["707.10c"],
        &["a-copy-with-one-legal-target-is-not-asked-for-a-new-one"],
    ),
    (
        M::NewTargetsAddOne,
        &["707.10c"],
        &["a-copy-of-a-spell-with-one-of-two-targets-gains-no-second-one"],
    ),
    (
        M::NewTargetsDivideAgain,
        &["115.7f"],
        &[
            "a-copy-of-a-divided-spell-keeps-the-division-it-was-cast-with",
            "new-targets-for-a-divided-spell-keep-its-division",
            "a-real-copy-of-a-divided-spell-gives-new-targets-its-shares",
        ],
    ),
    (
        M::NewTargetReadsTheAbility,
        &["707.10c"],
        &[
            "a-copied-abilitys-new-target-has-less-power-than-its-source",
            "a-copied-abilitys-new-target-is-compared-with-its-source",
        ],
    ),
    (M::CopiedTargetChangesItsPlayer, &["707.10c"], &["a-real-copy-by-an-opponent-takes-what-the-kept-targets-of-its-own-opponents-name","a-real-copy-by-an-opponent-exiles-the-kept-target-of-each-player","a-real-copy-by-an-opponent-may-aim-at-the-caster-in-place-of-its-own-creature"]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CopyTargetMustChange, "gx-core::control::cast::resolving"),
    (M::CopyKeptTargetMayRepeat, "gx-core::control::cast::resolving"),
    (M::CopyDoneKeepsRepeat, "gx-core::control::cast::shared"),
    (M::SoleTargetAsked, "gx-core::control::cast::resolving"),
    (M::NewTargetsAddOne, "gx-core::control::cast::modes"),
    (M::NewTargetsDivideAgain, "gx-core::control::cast::modes"),
    (M::NewTargetReadsTheAbility, "gx-core::control::cast::candidates"),
    (M::CopiedTargetChangesItsPlayer, "gx-core::control::cast::places"),
];
