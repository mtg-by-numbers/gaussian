// group: HeldCondition + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::held_condition`: the engine points of a
//! held play permission that holds only in a turn its controller attacked with
//! a watched creature (#4402; CR 611.2a, 508.1a), one-line wrong branches
//! behind `gx_state::mutant::on("name")` in
//! `gx-core::control::cast::origin::exile_permit` and `gx-core::act::tally`.
//! Compiled in a debug build only.

group! {
    HeldCondition;
    /// The permission never asks its condition: the card may be played in any
    /// turn (CR 611.2a).
    ConditionIgnored,
    /// A watch of attackers counts every declared attacker, whatever the
    /// filter says (CR 508.1a): a nontoken attack satisfies "a token".
    AttackWatchCountsAny,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ConditionIgnored, "held-permit-condition-ignored"),
    (M::AttackWatchCountsAny, "attack-watch-counts-any-attacker"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ConditionIgnored,
        &["508.1a"],
        &["a-held-permission-needs-a-turn-you-attacked-with-a-token"],
    ),
    (
        M::AttackWatchCountsAny,
        &["508.1a"],
        &["a-held-permission-needs-a-turn-you-attacked-with-a-token"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::ConditionIgnored,
        "gx-core::control::cast::origin::exile_permit",
    ),
    (M::AttackWatchCountsAny, "gx-core::act::tally"),
];
