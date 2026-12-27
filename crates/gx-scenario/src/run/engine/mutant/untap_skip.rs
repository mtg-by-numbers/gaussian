// group: UntapSkip + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::untap_skip`: the wrong compiles of "permanents don't untap during
//! that player's next untap step" (CR 502.3, 611.2c), each behind `toggle::on("name")` ([`toggle`] names
//! it); debug builds only.

group! {
    UntapSkip;
    /// The permanents that are there as the effect begins are marked, and no others (wrong, CR 611.2c).
    UntapSkipMarksNow,
    /// "Creatures don't untap" keeps only that player's own creatures tapped (wrong, CR 502.3).
    UntapSkipOwnOnly,
}

/// The toggle name a wrong compile turns on.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::UntapSkipMarksNow => "untap-skip-marks-now",
        M::UntapSkipOwnOnly => "untap-skip-own-only",
    }
}

/// No wrong engine is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong engine, its CR id and the scenario stems it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::UntapSkipMarksNow,
        &["502.3", "611.2c"],
        &[
            "a-real-land-that-came-after-the-untap-ban-stays-tapped-too",
            "a-real-creature-taken-after-the-untap-ban-untaps-for-its-new-controller",
        ],
    ),
    (
        M::UntapSkipOwnOnly,
        &["502.3"],
        &["a-real-untap-ban-on-all-creatures-holds-those-another-player-would-untap"],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::UntapSkipMarksNow, "gx-compile::routine::untap_next"),
    (M::UntapSkipOwnOnly, "gx-compile::routine::untap_next"),
];
