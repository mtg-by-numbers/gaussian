// group: EnterCounters + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::enter_counters`: wrong lowerings for the
//! keywords fading, ravenous and vanishing (CR 702.32a, 702.156a, 702.63a), which enters with counters and adds an upkeep
//! trigger (#4858). A variant is a one-line wrong branch in
//! `gx-front::lower::mech::kw3::ent_counters` behind `toggle::on("name")`
//! ([`toggle`] names it). Compiled in a debug build only.

group! {
    EnterCounters;
    /// Fading enters with one fade counter, whatever its number is (wrong,
    /// CR 702.32a).
    EntersWithOneFadeCounter,
    /// Fading sacrifices the permanent as its last counter would go, one
    /// upkeep early (wrong, CR 702.32a).
    FadingSacrificesAtLast,
    /// Fading never sacrifices: with no counter left nothing happens (wrong,
    /// CR 702.32a).
    FadingNoSacrifice,
    /// Ravenous enters with one +1/+1 counter, whatever X was (wrong, CR
    /// 702.156a).
    RavenousOneCounter,
    /// Ravenous draws at X of four or more, one early (wrong, CR 702.156a).
    RavenousBoundFour,
    /// Ravenous draws whatever X was: its "if" is gone (wrong, CR 702.156a,
    /// 603.4).
    RavenousNoBound,
    /// Vanishing N enters with one time counter, whatever N is (wrong, CR
    /// 702.63a).
    VanishingEntersOne,
    /// Vanishing takes no time counter off at the upkeep (wrong, CR 702.63a).
    VanishingNoRemoval,
    /// Vanishing sacrifices nothing when the last time counter goes (wrong,
    /// CR 702.63a).
    VanishingNoSacrifice,
    /// A choice of counters that an escaped creature enters with is made however it entered (wrong, CR 614.1c,
    /// 702.138c).
    CounterChoiceAlways,
}

/// The toggle name a wrong lowering turns on in `gx_front::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::EntersWithOneFadeCounter => "fading-enters-one",
        M::FadingSacrificesAtLast => "fading-sacrifices-at-last",
        M::FadingNoSacrifice => "fading-no-sacrifice",
        M::RavenousOneCounter => "ravenous-one-counter",
        M::RavenousBoundFour => "ravenous-bound-four",
        M::RavenousNoBound => "ravenous-no-bound",
        M::VanishingEntersOne => "vanishing-enters-one",
        M::VanishingNoRemoval => "vanishing-no-removal",
        M::VanishingNoSacrifice => "vanishing-no-sacrifice",
        M::CounterChoiceAlways => "enter-counter-choice-always",
    }
}

/// No wrong lowering is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill on an `[expect]`
/// fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CounterChoiceAlways,
        &["702.138c"],
        &["an-escaped-creature-enters-with-the-counter-chosen-and-a-cast-one-with-none"],
    ),
    (
        M::EntersWithOneFadeCounter,
        &["702.32", "702.32a"],
        &["a-real-fading-creature-enters-with-its-fade-counters"],
    ),
    (
        M::FadingSacrificesAtLast,
        &["702.32a"],
        &["a-real-fading-creature-loses-a-counter-and-is-sacrificed-when-it-cannot"],
    ),
    (
        M::FadingNoSacrifice,
        &["702.32a"],
        &["a-real-fading-creature-loses-a-counter-and-is-sacrificed-when-it-cannot"],
    ),
    (
        M::RavenousOneCounter,
        &["702.156", "702.156a"],
        &[
            "a-real-ravenous-creature-cast-with-five-draws-a-card",
            "a-real-ravenous-creature-cast-with-four-draws-nothing",
            "a-real-ravenous-creature-cast-with-zero-draws-nothing",
        ],
    ),
    (
        M::RavenousBoundFour,
        &["702.156a"],
        &["a-real-ravenous-creature-cast-with-four-draws-nothing"],
    ),
    (
        M::RavenousNoBound,
        &["702.156a"],
        &["a-real-ravenous-creature-cast-with-zero-draws-nothing"],
    ),
    (
        M::VanishingEntersOne,
        &["702.63a"],
        &["a-real-vanishing-creature-enters-with-its-time-counters"],
    ),
    (
        M::VanishingNoRemoval,
        &["702.63a"],
        &["a-real-vanishing-creature-loses-a-counter-each-upkeep-and-is-sacrificed-at-the-last"],
    ),
    (
        M::VanishingNoSacrifice,
        &["702.63a"],
        &["a-real-vanishing-creature-loses-a-counter-each-upkeep-and-is-sacrificed-at-the-last"],
    ),
];

/// The module each wrong lowering breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CounterChoiceAlways, "gx-compile::enter"),
    (M::EntersWithOneFadeCounter, "gx-front::lower::mech::kw3::ent_counters"),
    (M::FadingSacrificesAtLast, "gx-front::lower::mech::kw3::ent_counters"),
    (M::FadingNoSacrifice, "gx-front::lower::mech::kw3::ent_counters"),
    (M::RavenousOneCounter, "gx-front::lower::mech::kw3::ravenous"),
    (M::RavenousBoundFour, "gx-front::lower::mech::kw3::ravenous"),
    (M::RavenousNoBound, "gx-front::lower::mech::kw3::ravenous"),
    (M::VanishingEntersOne, "gx-front::lower::mech::kw3::vanishing"),
    (M::VanishingNoRemoval, "gx-front::lower::mech::kw3::vanishing"),
    (M::VanishingNoSacrifice, "gx-front::lower::mech::kw3::vanishing"),
];
