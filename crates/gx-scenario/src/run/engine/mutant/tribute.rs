// group: Tribute + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::tribute`: wrong engines of tribute
//! (CR 702.104a, 702.104b; #4969), engine points in
//! `gx-core::control::replace::entry::tribute` and `gx-core::chosen`
//! (`POINTS`). Debug builds only.

group! {
    Tribute;
    /// The permanent's controller answers the question meant for the opponent
    /// (wrong, CR 702.104a).
    ControllerAnswers,
    /// The counters come whether or not the opponent paid (wrong, CR 702.104a).
    CountersWhenDeclined,
    /// "If tribute wasn't paid" holds when it was paid (wrong, CR 702.104b).
    UnpaidReadsPaid,
}

/// The `gx_state::mutant::on` name each engine point turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ControllerAnswers, "tribute-controller-decides"),
    (M::CountersWhenDeclined, "tribute-counters-always"),
    (M::UnpaidReadsPaid, "tribute-cond-inverted"),
];

/// No wrong engine is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill on an `[expect]`
/// fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ControllerAnswers,
        &["702.104a"],
        &["tribute-asks-the-opponent-the-controller-chose"],
    ),
    (
        M::CountersWhenDeclined,
        &["702.104a"],
        &["tribute-declined-leaves-the-creature-small-and-fires-its-trigger"],
    ),
    (
        M::UnpaidReadsPaid,
        &["702.104b"],
        &[
            "tribute-asks-the-opponent-the-controller-chose",
            "tribute-declined-leaves-the-creature-small-and-fires-its-trigger",
        ],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ControllerAnswers, "gx-core::control::replace::entry::tribute"),
    (M::CountersWhenDeclined, "gx-core::control::replace::entry::tribute"),
    (M::UnpaidReadsPaid, "gx-core::chosen"),
];
