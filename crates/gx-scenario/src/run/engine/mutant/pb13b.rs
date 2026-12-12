//! `gx-scenario::run::engine::mutant::pb13b`: the wrong engines of the
//! partial-burndown 13b lane (CR 122.6a, 111.10t, 111.10w, 208.2b). Each one
//! breaks what the entry or a predefined token carries, so the scenario of
//! its row fails on an `[expect]` fact rather than on a refusal.

use super::hooks::Hooks;

group! {
    Pb13b;
    /// The counters an entering object receives name the card's *owner* as the
    /// player who put them instead of the controller it enters under, so a
    /// "whenever you put counters" row does not hear the caster of a card it
    /// does not own (CR 122.6a broken).
    EntryCountersByOwner,
    /// A colourless Vibranium token loses indestructible, so a destroy effect
    /// takes it (CR 111.10w broken).
    PredefinedTokenWrong,
    /// A creature's entry size is its printed size, not the size its
    /// controller chooses as it enters (CR 208.2b, 614.12a): no choice is
    /// posed with the entry, and an entering trigger reads the last listed
    /// size instead of the one chosen.
    EntrySizeAfterEntry,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it: none is rule-wide, since each one reads a word of this lane's
/// own (the rows are in `SCOPED`).
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::EntrySizeAfterEntry, &["614.12a"], &["an-entry-size-choice-sets-the-base-size"]),
    (
        M::EntryCountersByOwner,
        &["122.6a", "122.6"],
        &["an-entry-s-counters-are-put-by-its-controller"],
    ),
    (
        M::PredefinedTokenWrong,
        &["111.10w", "111.10"],
        &["a-vibranium-token-is-indestructible-and-makes-restricted-mana"],
    ),
    (
        M::EntrySizeAfterEntry,
        &["208.2b", "614.12a"],
        &["an-entry-size-choice-sets-the-base-size"],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::EntryCountersByOwner, "gx-core::act::entering"),
    (M::PredefinedTokenWrong, "gx-prog::table"),
    (M::EntrySizeAfterEntry, "gx-core::act::entering"),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): none, since each one only reads a card-table word
/// differently and takes no `before`/`after` snapshot.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::NONE
}

impl Hooks for M {}
