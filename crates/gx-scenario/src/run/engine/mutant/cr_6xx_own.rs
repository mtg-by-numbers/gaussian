// group: Cr6xxOwn + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_6xx_own`: a wrong engine of its own
//! for ids of CR 6xx whose only kill the ledger credited to a neighbour (#4806;
//! one id per kill, #3507). Each variant turns on an engine point that breaks
//! the one rule and nothing else the scenario cites. Compiled in a debug build only.

group! {
    Cr6xxOwn;
    /// The one-shot effect that makes a delayed trigger also pends its routine
    /// at once (wrong, CR 610.2).
    DelayedEffectAlsoNow,
    /// A permanent entering the battlefield is stamped backwards, so a later
    /// entrant is the older one (wrong, CR 613.7d).
    EntryStampOldest,
    /// The active player, not the affected one, orders replacement effects
    /// (wrong, CR 616.1e).
    DeciderIsActive,
    /// A replaced event's children start with no applied set, so a
    /// replacement applies again to them (wrong, CR 616.1f, 614.5).
    ChildrenStartUnapplied,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::DelayedEffectAlsoNow, "delayed-effect-also-now"),
    (M::EntryStampOldest, "battlefield-entry-stamp-reversed"),
    (M::DeciderIsActive, "replace-decider-active"),
    (M::ChildrenStartUnapplied, "replace-children-start-unapplied"),
];

/// No point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: the one CR id and the scenario stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DelayedEffectAlsoNow,
        &["610.2"],
        &["an-ability-creates-a-delayed-trigger-for-its-controller"],
    ),
    (
        M::EntryStampOldest,
        &["613.7d"],
        &["a-later-static-overrides-an-earlier-one"],
    ),
    (
        M::DeciderIsActive,
        &["616.1e"],
        &["the-affected-player-orders-replacements-not-the-active-one"],
    ),
    (
        M::ChildrenStartUnapplied,
        &["616.1f"],
        &["three-draw-replacements-apply-once-each"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::DelayedEffectAlsoNow, "gx-core::exec::delay"),
    (M::EntryStampOldest, "gx-state::zone"),
    (M::DeciderIsActive, "gx-core::control::replace"),
    (M::ChildrenStartUnapplied, "gx-core::replace"),
];
