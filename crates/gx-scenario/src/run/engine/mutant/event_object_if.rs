// group: EventObjectIf + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::event_object_if`: the wrong lowerings of an intervening
//! "if" about the object a trigger's event is about (CR 603.4, 603.10a, 608.2h), branches in `gx-front` behind `toggle::on("name")` ([`toggle`]
//! names them).

group! {
    EventObjectIf;
    /// The object is not tested as the event occurs (wrong, CR 603.4): the ability triggers
    /// for any object.
    SubjectIfNotTestedAtEvent,
    /// The object is not tested again as the ability resolves (wrong, CR 603.4).
    SubjectIfNotRetested,
}

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::SubjectIfNotTestedAtEvent,
        &["608.2h"],
        &[
            "a-real-equipment-asks-what-its-bearer-was-when-it-died",
            "a-real-dies-trigger-asks-which-counters-the-creature-had",
        ],
    ),
    (
        M::SubjectIfNotRetested,
        &["608.2h"],
        &["a-real-enters-trigger-finds-no-counter-left-as-it-resolves"],
    ),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::SubjectIfNotTestedAtEvent,
        "gx-front::lower::lanes::evsubj_ref",
    ),
    (
        M::SubjectIfNotRetested,
        "gx-front::lower::lanes::evsubj_ref",
    ),
];

/// The toggle name a wrong lowering turns on in `gx_front::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::SubjectIfNotTestedAtEvent => "subject-if-not-tested-at-event",
        M::SubjectIfNotRetested => "subject-if-not-retested",
    }
}
