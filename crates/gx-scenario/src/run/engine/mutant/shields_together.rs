// group: ShieldsTogether + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::shields_together`: engine points for several prevention shields that meet damage
//! dealt at once (`gx-core::replace::contest`; CR 615.3, 615.7). A variant is a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    ShieldsTogether;
    /// Each shield is weighed against the later damage as if it were the only one (wrong, CR 615.3, 615.7).
    ShieldWeighedAlone,
    /// At the question on a later row, a shield passed over for damage that is dealt is not known to be owed (wrong,
    /// CR 615.7).
    ShieldPassedOverForgotten,
    /// Damage that a shield moved to another recipient, or to the same one, counts as damage the shield was passed over
    /// for (wrong, CR 614.5, 614.9).
    MovedDamageOwesShield,
    /// A made "the next time" that only changes the amount stays after its first use (wrong, CR 614.1a).
    MadeNextTimeStays,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ShieldWeighedAlone, "shield-weighed-alone"),
    (M::ShieldPassedOverForgotten, "shield-passed-over-forgotten"),
    (M::MovedDamageOwesShield, "moved-damage-owes-shield"),
    (M::MadeNextTimeStays, "made-next-time-stays"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ShieldWeighedAlone,
        &["615.3"],
        &["two-equal-shields-that-cover-two-attackers-ask-nothing"],
    ),
    (
        M::ShieldPassedOverForgotten,
        &["615.7"],
        &["a-shield-passed-over-for-dealt-damage-is-used-where-protection-covers"],
    ),
    (
        M::MovedDamageOwesShield,
        &["614.9"],
        &["damage-that-a-shield-moved-does-not-use-up-the-rest-of-it"],
    ),
    (
        M::MadeNextTimeStays,
        &["614.1a", "614.6"],
        &[
            "a-made-next-time-double-damage-ends-with-the-first-combat-damage",
            "a-real-enchantment-gains-life-in-place-of-the-next-draw-of-the-turn",
            "a-real-instant-has-a-player-draw-seven-instead-of-losing",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ShieldWeighedAlone, "gx-core::replace"),
    (M::ShieldPassedOverForgotten, "gx-core::replace"),
    (M::MovedDamageOwesShield, "gx-core::replace"),
    (M::MadeNextTimeStays, "gx-core::replace"),
];
