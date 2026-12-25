// group: SubjectIfOther + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::subject_if_other`: the wrong compile of an intervening "if"
//! that compares an object that left with another object (CR 603.4); debug builds only.

group! {
    SubjectIfOther;
    /// The number of the other object is read once, as the event happens (wrong, CR 603.4).
    SubjectIfOtherReadOnce,
}

/// The compile toggle each wrong compile turns on.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::SubjectIfOtherReadOnce => "subject-if-other-read-once",
    }
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong compile, its CR id and the scenario stems it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::SubjectIfOtherReadOnce,
    &["608.2h"],
    &["a-real-creature-that-outgrew-the-dead-one-gets-no-counter"],
)];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[(
    M::SubjectIfOtherReadOnce,
    "gx-front::lower::lanes::subj_if",
)];
