// group: Cr711Real + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_711_real`: a wrong engine of its own
//! for each real leveler card that compiles (CR 702.87, 711.2). Each is a
//! one-line wrong branch in `gx-front::lower::stages` behind `toggle::on("name")`
//! ([`toggle`] names it), turned on while the scenario's `oracle` card table is
//! built. Compiled in a debug build only.

group! {
    Cr711Real;
    /// A level band with a greatest level lowers with none, so it never ends
    /// and the next band's keyword joins it (wrong, CR 711.2a).
    LevelBandUpperDropped,
    /// An activated ability inside a level band is offered at any level
    /// (wrong, CR 711.2a, 602.5b).
    LevelBandActivationUngated,
}

/// The toggle name each wrong lowering turns on in `gx_front::toggle`.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::LevelBandUpperDropped => Some("level-band-upper-dropped"),
        M::LevelBandActivationUngated => Some("level-band-activation-ungated"),
    }
}

/// No wrong engine is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill on an `[expect]`
/// fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::LevelBandUpperDropped,
        &["711.2a"],
        &["a-real-leveler-swaps-its-keyword-band-for-the-next"],
    ),
    (
        M::LevelBandUpperDropped,
        &["711.2"],
        &["a-real-leveler-swaps-its-keyword-band-for-the-next"],
    ),
    (
        M::LevelBandActivationUngated,
        &["711.2a"],
        &["a-real-leveler-ability-works-only-in-its-band"],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::LevelBandUpperDropped, "gx-front::lower::stages"),
    (M::LevelBandActivationUngated, "gx-front::lower::stages"),
];
