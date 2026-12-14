// group: CrCompileKeywordAct + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_compile_keyword_act`: the wrong
//! compiles of the keyword actions of `KeywordAct` (CR 500.7, 701.37a, 702.26a), each a `toggle::on("name")` branch in `gx-compile` ([`toggle`]
//! names it), turned on while the scenario's `oracle` card table is built.

group! {
    CrCompileKeywordAct;
    /// An extra turn goes to the ability's controller, whoever the card
    /// names as the player who takes it (wrong, CR 500.7).
    ExtraTurnForController,
    /// Monstrosity puts its counters even on a permanent that is monstrous
    /// already (wrong, CR 701.37a).
    MonstrosityRepeats,
    /// A phase-out is done one at a time: only the first chosen target phases
    /// out and the others stay (wrong, CR 702.26a).
    PhaseOutOneByOne,
    /// It becomes night is compiled as it becomes day (wrong, CR 732.1).
    BecomeNightIsDay,
    /// "If it's night" is tested as "if it's day" (wrong, CR 732.1).
    NightReadsAsDay,
}

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ExtraTurnForController,
        &["500.7"],
        &["a-real-extra-turn-spell-gives-its-target-player-the-next-turn"],
    ),
    (
        M::MonstrosityRepeats,
        &["701.37a"],
        &["a-real-monstrosity-puts-its-counters-once"],
    ),
    (
        M::PhaseOutOneByOne,
        &["702.26a"],
        &["a-real-phase-out-spell-phases-out-each-target-together"],
    ),
    (
        M::BecomeNightIsDay,
        &["732.1"],
        &["a-real-night-spell-hears-the-day-night-trigger"],
    ),
    (
        M::NightReadsAsDay,
        &["732.1"],
        &["a-real-night-condition-shrinks-a-creature-more"],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ExtraTurnForController, "gx-compile::routine::keyword_act"),
    (M::MonstrosityRepeats, "gx-compile::routine::keyword_act"),
    (M::PhaseOutOneByOne, "gx-compile::routine::keyword_act"),
    (M::BecomeNightIsDay, "gx-compile::routine::keyword_act"),
    (M::NightReadsAsDay, "gx-compile::routine::keyword_act"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::ExtraTurnForController => "extra-turn-for-controller",
        M::MonstrosityRepeats => "monstrosity-repeats",
        M::PhaseOutOneByOne => "phase-out-one-by-one",
        M::BecomeNightIsDay => "become-night-is-day",
        M::NightReadsAsDay => "night-reads-as-day",
    }
}
