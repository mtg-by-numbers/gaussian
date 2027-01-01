// group: Cr6xxOwnD + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_6xx_own_d`: a wrong engine of its own
//! for ids of CR 6xx an earlier batch left open (#4806; one id per kill,
//! #3507). Each variant turns on an engine point that breaks the one rule and
//! nothing else its scenario cites. Compiled in a debug build only.

group! {
    Cr6xxOwnD;
    /// An effect made by a spell or ability takes its source's timestamp, not
    /// the moment it is created (wrong, CR 613.7b).
    EffectStampedAtSource,
    /// A static ability's effect reaches only objects that were on the
    /// battlefield before its source (wrong, CR 611.3b).
    StaticLockedAtEntry,
    /// A prevention shield is spent by the first source that uses it (wrong,
    /// CR 615.3).
    ShieldEndsAtFirstUse,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::EffectStampedAtSource, "effect-stamped-at-source"),
    (M::StaticLockedAtEntry, "static-locked-at-entry"),
    (M::ShieldEndsAtFirstUse, "shield-ends-at-first-use"),
];

/// No point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: the one CR id and the scenario stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::EffectStampedAtSource,
        &["613.7b"],
        &["a-spells-effect-is-stamped-when-it-resolves-not-when-cast"],
    ),
    (
        M::StaticLockedAtEntry,
        &["611.3b"],
        &["a-static-effect-reaches-objects-that-arrive-later"],
    ),
    (
        M::StaticLockedAtEntry,
        &["611.3"],
        &["a-static-effect-ends-when-its-source-leaves"],
    ),
    (
        M::ShieldEndsAtFirstUse,
        &["615.3"],
        &["a-real-spell-prevents-damage-to-you-and-your-permanents"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::EffectStampedAtSource, "gx-state::event"),
    (M::StaticLockedAtEntry, "gx-view::chars"),
    (M::ShieldEndsAtFirstUse, "gx-state::event"),
];
