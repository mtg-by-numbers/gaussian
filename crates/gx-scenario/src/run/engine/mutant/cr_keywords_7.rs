// group: CrKeywords7 + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_keywords_7`: a wrong engine of its own
//! for the keyword actions built in #4858's seventh batch (learn). Each is a
//! wrong lowering behind `toggle::on("name")` ([`toggle`] names it); debug
//! builds only.

group! {
    CrKeywords7;
    /// Learn is not optional: the discard and the draw always happen (wrong,
    /// CR 701.48a).
    LearnForced,
    /// Learn discards the card and draws none (wrong, CR 701.48a).
    LearnNoDraw,
}

/// The toggle name a wrong lowering turns on in `gx_front::toggle`.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::LearnForced => Some("learn-forced"),
        M::LearnNoDraw => Some("learn-no-draw"),
    }
}

/// No wrong engine is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong engine, its CR id and the scenario stem it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::LearnForced,
        &["701.48a"],
        &["a-real-learn-creature-may-be-declined-and-then-does-nothing"],
    ),
    (
        M::LearnNoDraw,
        &["701.48a"],
        &["a-real-learn-creature-may-discard-a-card-and-draws-one"],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::LearnForced, "gx-front::lower::keyword_act"),
    (M::LearnNoDraw, "gx-front::lower::keyword_act"),
];
