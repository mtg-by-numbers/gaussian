//! `gx-scenario::run::engine::mutant::eng_trig`: engine points for triggered
//! abilities (CR 603.6b). A variant is a one-line wrong branch in `gx-core`
//! behind `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name
//! on for each engine call (docs/hld/16-scenarios.md, "Engine points").
//! Compiled in a debug build only. To add one: a variant, a `POINTS` row, a
//! `SCOPED` row, a `HOMES` row and the `on(..)` call site.

group! {
    EngTrig;
    /// The after-write trigger probe runs without first refreshing the view,
    /// so it reads the entered permanent's characteristics from before it was
    /// on the battlefield (CR 603.6b).
    AfterWriteStaleView,
    /// A created prevention shield's source clause no longer rechecks the
    /// source's subtype when the damage would be dealt (CR 609.7b).
    ShieldSubtypeNotRechecked,
    /// A compiled card's delayed trigger that follows one object triggers on
    /// any object's event (CR 603.7c).
    DelayedNamedIgnored,
    /// A compiled card's delayed trigger "this turn" never ends (CR 603.7b).
    DelayedThisTurnLasts,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::AfterWriteStaleView, "after-write-stale-view"),
    (M::ShieldSubtypeNotRechecked, "shield-subtype-not-rechecked"),
    (M::DelayedNamedIgnored, "delayed-named-ignored"),
    (M::DelayedThisTurnLasts, "delayed-this-turn-lasts"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AfterWriteStaleView,
        &["603.6b", "611.3c"],
        &["an-enters-trigger-sees-the-types-a-static-gives-as-it-enters"],
    ),
    (
        M::ShieldSubtypeNotRechecked,
        &["609.7b"],
        &["a-prevention-shield-rechecks-the-source-when-damage-is-dealt"],
    ),
    (
        M::DelayedNamedIgnored,
        &["601.2c"],
        &["a-real-spells-delayed-trigger-follows-only-its-target"],
    ),
    (
        M::DelayedThisTurnLasts,
        &["601.2c"],
        &["a-real-spells-delayed-trigger-ends-with-the-turn"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AfterWriteStaleView, "gx-core::trigger"),
    (M::ShieldSubtypeNotRechecked, "gx-core::replace"),
    (M::DelayedNamedIgnored, "gx-core::trigger"),
    (M::DelayedThisTurnLasts, "gx-core::exec::delay"),
];
