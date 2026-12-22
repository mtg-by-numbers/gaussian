// group: EngUntapLock + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_untap_lock`: engine point for
//! controller-following next-untap locks (CR 502.3, 611.2a). A variant is a
//! one-line wrong branch in `gx-core` behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    EngUntapLock;
    /// `DESIGNATE obj, OBJ_SKIP_UNTAP` pins the permanent's controller at
    /// resolution time instead of following controller changes (wrong, CR
    /// 502.3, 611.2a).
    SkipUntapPinsController,
    /// `DESIGNATE obj, OBJ_SKIP_YOUR_UNTAP, seat` locks the untap step of the
    /// player who controls the permanent as the ability resolves, not of the
    /// ability's controller (wrong, CR 109.5).
    YourUntapReadsController,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::SkipUntapPinsController, "skip-untap-pins-controller"),
    (M::YourUntapReadsController, "your-untap-reads-controller"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::SkipUntapPinsController,
        &["502.3"],
        &[
            "a-skip-untap-lock-follows-its-permanents-controller",
            "a-real-its-controllers-untap-lock-still-follows-the-creature",
        ],
    ),
    (
        M::YourUntapReadsController,
        &["502.3"],
        &["a-real-your-untap-lock-is-the-activators-when-the-source-is-taken-first"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::SkipUntapPinsController,
        "gx-core::exec::status::skip_next_untap",
    ),
    (
        M::YourUntapReadsController,
        "gx-core::exec::status::skip_next_untap",
    ),
];
