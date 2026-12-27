// group: EngExcess + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_excess`: the engine points for the
//! excess damage a damage trigger or a resolving spell reads (CR 120.10). A variant is a one-line
//! wrong branch behind `gx_state::mutant::on("name")`; `CoreEngine` turns the
//! `POINTS` name on for each engine call (docs/hld/16-scenarios.md, "Engine
//! points"). Compiled in a debug build only.

group! {
    EngExcess;
    /// The excess damage is read against each source's own damage, not the
    /// whole event batch, so two sources that are each under lethal damage
    /// together show none (CR 120.10 broken).
    ExcessReadPerSource,
    /// The damage marked on a creature already does not count toward lethal damage (CR 120.4a
    /// broken).
    ExcessIgnoresMarkedDamage,
    /// Damage from a source with deathtouch is lethal only at the creature's toughness (CR 702.2c
    /// broken).
    ExcessIgnoresDeathtouch,
    /// Only a creature is dealt excess damage (CR 120.10 broken).
    PlaneswalkerExcessUnread,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ExcessReadPerSource, "excess-per-source"),
    (M::ExcessIgnoresMarkedDamage, "excess-ignores-marked-damage"),
    (M::ExcessIgnoresDeathtouch, "excess-ignores-deathtouch"),
    (M::PlaneswalkerExcessUnread, "excess-of-creatures-only"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ExcessReadPerSource,
        &["120.10"],
        &["excess-damage-is-read-over-the-whole-batch"],
    ),
    (
        M::ExcessIgnoresMarkedDamage,
        &["120.10"],
        &["a-real-second-hit-of-the-turn-counts-its-own-excess-damage"],
    ),
    (
        M::ExcessIgnoresDeathtouch,
        &["702.2c"],
        &["a-real-hit-with-deathtouch-is-all-excess-but-one"],
    ),
    (
        M::PlaneswalkerExcessUnread,
        &["120.10"],
        &["a-real-hit-on-a-planeswalker-counts-the-damage-over-its-loyalty"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ExcessReadPerSource, "gx-core::replace::excess"),
    (M::ExcessIgnoresMarkedDamage, "gx-core::replace::excess"),
    (M::ExcessIgnoresDeathtouch, "gx-core::replace::excess"),
    (M::PlaneswalkerExcessUnread, "gx-core::replace::excess"),
];
