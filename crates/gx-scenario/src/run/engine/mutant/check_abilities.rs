// group: CheckAbilities + HOMES + SCOPED + POINTS
//! Engine points: a combat check over the creatures without abilities (CR 113.10),
//! behind `gx_state::mutant::on("name")` in a debug build (docs/hld/16-scenarios.md, "Engine points").

group! {
    CheckAbilities;
    /// No creature is read to have an ability (wrong, CR 113.10).
    CombatCheckAbilitiesUnread,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
(M::CombatCheckAbilitiesUnread, "combat-check-abilities-unread"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenarios each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
(M::CombatCheckAbilitiesUnread, &["113.1a"], &["a-real-leader-lets-only-creatures-without-abilities-assign-as-though-unblocked"]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
(M::CombatCheckAbilitiesUnread, "gx-core::control::combat::checks"),
];
