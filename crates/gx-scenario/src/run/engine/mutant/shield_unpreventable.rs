// group: ShieldUnpreventable + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::shield_unpreventable`: the engine points for damage that can't be
//! prevented (`gx-core::replace::shield`; CR 615.7, 615.8, 615.12). A variant is a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    ShieldUnpreventable;
    /// Damage that can't be prevented uses up a "next time" shield (wrong, CR 615.12: it does not reduce a shield).
    NextTimeUsedUp,
    /// Protection is asked before the effect that says that damage can't be prevented (wrong, CR 615.12, 702.16e).
    ProtectionBeforeCantBePrevented,
    /// A shield is held for a later damage row that it can't prevent, so its player is asked to split it (wrong, CR 615.7, 615.12).
    ShieldKeptForDamageItCantPrevent,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::NextTimeUsedUp, "unpreventable-ends-next-time-shield"),
    (M::ProtectionBeforeCantBePrevented, "protection-before-cant-be-prevented"),
    (M::ShieldKeptForDamageItCantPrevent, "shield-kept-for-damage-it-cant-prevent"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::NextTimeUsedUp,
        &["615.12"],
        &["a-next-time-shield-is-not-used-up-by-unpreventable-damage"],
    ),
    (
        M::ProtectionBeforeCantBePrevented,
        &["615.12"],
        &["a-real-enchantment-lets-protection-prevent-nothing"],
    ),
    (
        M::ShieldKeptForDamageItCantPrevent,
        &["615.12"],
        &["a-real-avatar-stops-the-prevention-of-its-own-damage-only"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::NextTimeUsedUp, "gx-core::replace"),
    (M::ProtectionBeforeCantBePrevented, "gx-core::replace"),
    (M::ShieldKeptForDamageItCantPrevent, "gx-core::replace"),
];
