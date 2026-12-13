// group: EnterCounters + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::enter_counters`: wrong lowerings for the
//! keywords fading and ravenous (CR 702.32a, 702.156a), which enters with counters and adds an upkeep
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
    }
}

/// No wrong lowering is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill on an `[expect]`
/// fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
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
];

/// The module each wrong lowering breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::EntersWithOneFadeCounter, "gx-front::lower::mech::kw3::ent_counters"),
    (M::FadingSacrificesAtLast, "gx-front::lower::mech::kw3::ent_counters"),
    (M::FadingNoSacrifice, "gx-front::lower::mech::kw3::ent_counters"),
    (M::RavenousOneCounter, "gx-front::lower::mech::kw3::ravenous"),
    (M::RavenousBoundFour, "gx-front::lower::mech::kw3::ravenous"),
    (M::RavenousNoBound, "gx-front::lower::mech::kw3::ravenous"),
];
