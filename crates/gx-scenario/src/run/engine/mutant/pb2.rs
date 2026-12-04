//! `gx-scenario::run::engine::mutant::pb2`: the wrong engines of the
//! player-level attack trigger words (CR 508.3b, 508.3d, 508.3e). Each drops
//! the bit that makes a row fire once for the first attacker of a combat (or
//! of a defended player), so the row fires once per attacker instead.

use super::hooks::Hooks;

group! {
    Pb2;
    /// "Whenever you attack" and "whenever you're attacked" lose
    /// `seat::FIRST`: one trigger per attacker, not one per combat
    /// (CR 508.3b, 508.3d).
    FirstIgnored,
    /// "Whenever you attack a player" loses `seat::EACH_PLAYER`: one trigger
    /// per combat, not one per player attacked (CR 508.3e).
    EachPlayerIgnored,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it: none is rule-wide, since each one reads a word this lane added
/// (the rows are in `SCOPED`).
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::FirstIgnored,
        &["508.3b", "508.3d"],
        &[
            "whenever-you-attack-triggers-once-per-combat",
            "you-are-attacked-triggers-once-per-attacked-seat",
        ],
    ),
    (
        M::EachPlayerIgnored,
        &["508.3e"],
        &["whenever-you-attack-a-player-triggers-per-player"],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::FirstIgnored, "gx-core::trigger"),
    (M::EachPlayerIgnored, "gx-core::trigger"),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): none, since each one only reads a card-table word
/// differently and takes no `before`/`after` snapshot.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::NONE
}

impl Hooks for M {}
