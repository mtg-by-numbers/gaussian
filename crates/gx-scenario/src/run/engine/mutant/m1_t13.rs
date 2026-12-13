//! `gx-scenario::run::engine::mutant::m1_t13`: the wrong engines of the
//! M1T-13 lane, a triggered mana ability from a permanent tapped for `{C}`
//! (CR 106.12a, 605.1b, 605.4a).
//!
//! - `PotentialMissesForManaTrigger` leaves the trigger's extra `{C}` out of
//!   the mana potential (601.2g), so the scenario's `castable` fails.
//! - `ForManaTriggerUsesStack` drops the row's marker, so the `Tap` event
//!   pends it as an ordinary trigger (605.1b) that resolves from the stack
//!   (605.4a), so the activation leaves one `{C}` in the pool, not two. It
//!   drops the same marker from a "sacrifice" mana trigger, which then waits
//!   on the stack while its sacrifice pays a mana ability.

use super::hooks::Hooks;

group! {
    M1T13;
    /// The extra `{C}` a "tapped for mana" trigger adds is missing from the
    /// mana potential, so a listing refuses a payment that can be made
    /// (CR 106.12a, 601.2g broken).
    PotentialMissesForManaTrigger,
    /// A "tapped for mana" trigger is a plain tap trigger: it waits on the
    /// stack instead of resolving as its triggering activation is under way
    /// (CR 605.1b, 605.4a broken).
    ForManaTriggerUsesStack,
    /// A tap is heard by the first "tapped for mana" row only: a second one
    /// adds nothing (CR 106.12a, 603.2, 605.4a broken).
    ForManaFirstRowOnly,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::PotentialMissesForManaTrigger, &["106.12a"]),
    (M::ForManaTriggerUsesStack, &["605.1b", "605.4", "605.4a"]),
];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::ForManaFirstRowOnly,
    &["605.4a"],
    &["two-tapped-for-mana-triggers-each-add-mana"],
)];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::PotentialMissesForManaTrigger, "control::activate::potential"),
    (M::ForManaTriggerUsesStack, "control::activate::mana_trigger"),
    (M::ForManaFirstRowOnly, "control::activate::mana_trigger"),
];

/// The snapshot and hook plan of this group's wrong engine: both change what
/// the compiled scenario's program says of its rows, so no engine snapshot is
/// read.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::NONE
}

impl Hooks for M {}
