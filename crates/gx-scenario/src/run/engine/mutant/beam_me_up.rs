// group: BeamMeUp + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::beam_me_up`: the wrong lowerings and compiles of beam me up (CR 702.196a), each
//! behind `toggle::on("name")` ([`toggle`] names it); debug builds only.

group! {
    BeamMeUp;
    /// The mana alone is paid, no creature is returned (wrong, CR 702.196a).
    ReturnDropped,
    /// A permanent that is no creature may be returned (wrong, CR 702.196a).
    AnyPermanent,
    /// The creature goes to exile, not to its owner's hand (wrong, CR 702.196a).
    CreatureExiled,
}

/// The toggle name a wrong lowering or compile turns on.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::ReturnDropped => "beam-up-return-dropped",
        M::AnyPermanent => "beam-up-any-permanent",
        M::CreatureExiled => "beam-up-exiles-the-creature",
    }
}

/// No wrong engine is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong engine, its CR id and the scenario stem it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::ReturnDropped, &["702.196a"], &["a-real-beam-me-up-cast-returns-a-creature-of-your-own"]),
    (M::AnyPermanent, &["702.196a"], &["a-real-beam-me-up-cast-returns-a-creature-of-your-own"]),
    (M::CreatureExiled, &["702.196a"], &["a-real-beam-me-up-cast-returns-a-creature-of-your-own"]),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ReturnDropped, "gx-compile::casting::yard"),
    (M::AnyPermanent, "gx-front::lower::mech::kw3::beam"),
    (M::CreatureExiled, "gx-front::lower::mech::kw3::beam"),
];
