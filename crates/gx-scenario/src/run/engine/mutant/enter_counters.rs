// group: EnterCounters + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::enter_counters`: wrong lowerings for the
//! keyword fading (CR 702.32a), which enters with counters and adds an upkeep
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
}

/// The toggle name a wrong lowering turns on in `gx_front::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::EntersWithOneFadeCounter => "fading-enters-one",
        M::FadingSacrificesAtLast => "fading-sacrifices-at-last",
        M::FadingNoSacrifice => "fading-no-sacrifice",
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
];

/// The module each wrong lowering breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::EntersWithOneFadeCounter, "gx-front::lower::mech::kw3::ent_counters"),
    (M::FadingSacrificesAtLast, "gx-front::lower::mech::kw3::ent_counters"),
    (M::FadingNoSacrifice, "gx-front::lower::mech::kw3::ent_counters"),
];
