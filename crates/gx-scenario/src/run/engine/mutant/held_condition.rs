// group: HeldCondition + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::held_condition`: the engine points of a
//! held play permission that holds only in a turn its controller attacked with
//! a watched creature (#4402; CR 611.2a, 508.1a), one-line wrong branches
//! behind `gx_state::mutant::on("name")` in
//! `gx-core::control::cast::origin::permit` and `gx-core::act::tally`.
//! Compiled in a debug build only.

group! {
    HeldCondition;
    /// The permission never asks its condition: the card may be played in any
    /// turn (CR 611.2a).
    ConditionIgnored,
    /// A watch of attackers counts every declared attacker, whatever the
    /// filter says (CR 508.1a): a nontoken attack satisfies "a token".
    AttackWatchCountsAny,
    /// Which watches have counted an attacker is not kept, so one that attacks again in the turn
    /// counts again for a filter that can change its answer (CR 508.1a).
    AttackWatchForgets,
    /// A creature that attacked before in the turn never counts for such a filter, though it did
    /// not pass it then (CR 508.1a).
    AttackWatchFirstOnly,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ConditionIgnored, "held-permit-condition-ignored"),
    (M::AttackWatchCountsAny, "attack-watch-counts-any-attacker"),
    (
        M::AttackWatchForgets,
        "attack-watch-forgets-whom-it-counted",
    ),
    (
        M::AttackWatchFirstOnly,
        "attack-watch-asks-the-first-attack-only",
    ),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ConditionIgnored,
        &["508.1a", "611.1"],
        &[
            "a-held-permission-needs-a-turn-you-attacked-with-a-token",
            "a-real-permission-while-its-card-is-exiled-asks-for-a-kavu-each-time",
        ],
    ),
    (
        M::AttackWatchCountsAny,
        &["508.1a"],
        &["a-held-permission-needs-a-turn-you-attacked-with-a-token"],
    ),
    (
        M::AttackWatchForgets,
        &["508.1a"],
        &[
            "two-merfolk-attacking-in-two-combats-are-two-merfolk",
            "a-creature-that-was-a-merfolk-as-it-first-attacked-counts-once",
            "a-creature-counts-for-each-kind-it-attacked-as",
        ],
    ),
    (
        M::AttackWatchFirstOnly,
        &["508.1a"],
        &["a-creature-that-is-a-merfolk-only-as-it-attacks-again-counts"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::ConditionIgnored,
        "gx-core::control::cast::origin::permit",
    ),
    (M::AttackWatchCountsAny, "gx-core::act::tally"),
    (M::AttackWatchForgets, "gx-core::act::tally::attacked"),
    (M::AttackWatchFirstOnly, "gx-core::act::tally"),
];
