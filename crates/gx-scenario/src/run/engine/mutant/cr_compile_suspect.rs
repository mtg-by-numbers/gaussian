// group: CrCompileSuspect + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_compile_suspect`: the wrong compiles of suspect on real cards (CR 701.60), each
//! behind `toggle::on("name")` ([`toggle`] names it); debug builds only.

group! {
    CrCompileSuspect;
    /// The effect has no suspect marker, so nothing reads the creature as suspected (wrong, CR 701.60a).
    SuspectRealUnmarked,
    /// A suspected creature may still block (wrong, CR 701.60c).
    SuspectRealBlocks,
    /// A creature that is suspected no longer stays suspected (wrong, CR 701.60a).
    UnsuspectDoesNothing,
}

/// The toggle name a wrong lowering or compile turns on.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::SuspectRealUnmarked => "suspect-real-unmarked",
        M::SuspectRealBlocks => "suspect-real-blocks",
        M::UnsuspectDoesNothing => "unsuspect-does-nothing",
    }
}

/// No wrong engine is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong engine, its CR id and the scenario stem it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::SuspectRealUnmarked, &["701.60a"], &["a-real-returned-creature-is-suspected-until-it-leaves"]),
    (M::SuspectRealBlocks, &["701.60c"], &["a-real-creature-suspected-as-it-enters-has-menace-and-cant-block"]),
    (M::UnsuspectDoesNothing, &["701.60a"], &["a-real-second-suspect-adds-nothing-and-one-end-ends-it"]),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::SuspectRealUnmarked, "gx-compile::effects::suspect"),
    (M::SuspectRealBlocks, "gx-compile::effects::suspect"),
    (M::UnsuspectDoesNothing, "gx-compile::routine::keyword_act::suspect"),
];
