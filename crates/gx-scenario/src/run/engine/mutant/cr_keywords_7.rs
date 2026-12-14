// group: CrKeywords7 + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_keywords_7`: a wrong engine of its own
//! for the keyword actions built in #4858's seventh batch (learn, earthbend, recruit, endure). Each is a
//! wrong lowering behind `toggle::on("name")` ([`toggle`] names it); debug
//! builds only.

group! {
    CrKeywords7;
    /// Learn is not optional: the discard and the draw always happen (wrong,
    /// CR 701.48a).
    LearnForced,
    /// Learn discards the card and draws none (wrong, CR 701.48a).
    LearnNoDraw,
    /// Earthbend gives the land no haste (wrong, CR 701.66a).
    EarthbendNoHaste,
    /// Earthbend never returns the land when it dies or is exiled (wrong,
    /// CR 701.66a).
    EarthbendNoReturn,
    /// The earthbent land returns untapped (wrong, CR 701.66a).
    EarthbendReturnsUntapped,
    /// Recruit makes the token whatever it discarded, a land included (wrong,
    /// CR 701.70a).
    RecruitAnyDiscard,
    /// Recruit never makes the token (wrong, CR 701.70a).
    RecruitNoToken,
    /// Endure always puts the counters: the controller is not asked (wrong,
    /// CR 701.63a).
    EndureCountersOnly,
    /// Endure's counter branch puts no counter (wrong, CR 701.63a).
    EndureNoCounters,
}

/// The toggle name a wrong lowering turns on in `gx_front::toggle`.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::LearnForced => Some("learn-forced"),
        M::LearnNoDraw => Some("learn-no-draw"),
        M::EarthbendNoHaste => Some("earthbend-no-haste"),
        M::EarthbendNoReturn => Some("earthbend-no-return"),
        M::EarthbendReturnsUntapped => Some("earthbend-returns-untapped"),
        M::RecruitAnyDiscard => Some("recruit-any-discard"),
        M::RecruitNoToken => Some("recruit-no-token"),
        M::EndureCountersOnly => Some("endure-counters-only"),
        M::EndureNoCounters => Some("endure-no-counters"),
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
    (
        M::EarthbendNoHaste,
        &["701.66a"],
        &["a-real-earthbend-makes-the-land-a-haste-creature-with-counters"],
    ),
    (
        M::EarthbendNoReturn,
        &["701.66a"],
        &[
            "a-real-earthbent-land-that-dies-returns-tapped",
            "a-real-earthbent-land-that-is-exiled-returns-tapped",
        ],
    ),
    (
        M::EarthbendReturnsUntapped,
        &["701.66a"],
        &["a-real-earthbent-land-that-dies-returns-tapped"],
    ),
    (
        M::RecruitAnyDiscard,
        &["701.70a"],
        &["a-real-recruit-after-discarding-a-land-card-makes-no-soldier"],
    ),
    (
        M::RecruitNoToken,
        &["701.70a"],
        &["a-real-recruit-after-discarding-a-nonland-card-makes-a-soldier"],
    ),
    (
        M::EndureCountersOnly,
        &["701.63a"],
        &["a-real-endure-may-make-a-spirit-token-instead"],
    ),
    (
        M::EndureNoCounters,
        &["701.63a"],
        &["a-real-endure-may-put-its-counters-on-the-creature"],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::LearnForced, "gx-front::lower::keyword_act"),
    (M::LearnNoDraw, "gx-front::lower::keyword_act"),
    (M::EarthbendNoHaste, "gx-front::lower::keyword_act"),
    (M::EarthbendNoReturn, "gx-front::lower::keyword_act"),
    (M::EarthbendReturnsUntapped, "gx-front::lower::keyword_act"),
    (M::RecruitAnyDiscard, "gx-front::lower::keyword_act"),
    (M::RecruitNoToken, "gx-front::lower::keyword_act"),
    (M::EndureCountersOnly, "gx-front::lower::keyword_act"),
    (M::EndureNoCounters, "gx-front::lower::keyword_act"),
];
