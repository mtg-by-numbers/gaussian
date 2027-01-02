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
    /// "Two or more other creatures" counts the event's object with the others (wrong, CR 603.4).
    OthersHoldTheSubject,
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
            "a-real-soldier-hears-a-spell-of-the-kind-of-the-card-it-exiled",
            "a-real-bat-hurts-each-player-who-plays-a-land-while-a-land-is-exiled",
            "a-real-ladder-counts-one-of-two-spells-of-one-mana-and-then-one-of-two",
        ],
    ),
    (
        M::SubjectIfNotRetested,
        &["608.2h"],
        &[
            "a-real-enters-trigger-finds-no-counter-left-as-it-resolves",
            "a-real-soldier-makes-nothing-once-the-card-it-exiled-has-left-exile",
            "a-real-ladder-counts-one-of-two-spells-of-one-mana-and-then-one-of-two",
        ],
    ),
    (
        M::SubjectIfNotRetested,
        &["603.4"],
        &["a-real-trigger-for-the-sixth-of-a-land-type-finds-too-few-others-later"],
    ),
    (
        M::OthersHoldTheSubject,
        &["603.4"],
        &["a-real-exile-of-an-arriving-creature-asks-for-two-others"],
    ),
    (M::SubjectIfNotTestedAtEvent, &["508.5"], &["a-real-ogre-hears-only-the-creatures-that-attack-its-controller"]),
    (M::SubjectIfNotRetested, &["508.5"], &["a-real-ogre-makes-nothing-once-the-creature-attacks-another-player"]),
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
    (
        M::OthersHoldTheSubject,
        "gx-front::lower::lanes::evsubj_ref",
    ),
];

/// The toggle name a wrong lowering turns on in `gx_front::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::SubjectIfNotTestedAtEvent => "subject-if-not-tested-at-event",
        M::SubjectIfNotRetested => "subject-if-not-retested",
        M::OthersHoldTheSubject => "subject-is-one-of-the-others",
    }
}
