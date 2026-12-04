//! `gx-scenario::run::engine::mutant::m1_t15`: the wrong engines of the
//! M1T-15 lane (choosing objects during resolution, CR 608.2d), here the
//! put-from-hand shape (`CHOOSE_HAND` then `PUT_ONTO_BATTLEFIELD`).
//!
//! - `PutFromHandTappedIgnored`: a card put from a hand enters untapped
//!   whatever the instruction says, because the wrong engine reads no flag
//!   (CR 614.1d).
//!
//! The mutation is program text (the lane needs no snapshot): it rewrites a
//! put-from-hand routine's `PUT_ONTO_BATTLEFIELD` flags only.

use super::hooks::Hooks;

group! {
    M1T15;
    /// A card put from a hand enters untapped whatever the instruction
    /// says: the wrong engine reads no `PUT_ONTO_BATTLEFIELD` flag
    /// (CR 614.1d).
    PutFromHandTappedIgnored,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::PutFromHandTappedIgnored,
    &["614.1d"],
    &["a-card-put-from-a-hand-onto-the-battlefield-enters-tapped"],
)];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): the mutation rewrites the routine's text before it is
/// assembled, so no earlier store is saved and no store hook runs.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::ext(false, false, false)
}

impl Hooks for M {
    fn text(self, t: &str) -> Option<String> {
        if self != M::PutFromHandTappedIgnored || !t.contains("CHOOSE_HAND") {
            return None;
        }
        // The tapped flag of the put-from-hand loop: `#1` enters tapped,
        // `#0` untapped (CR 614.1d).
        Some(t.replace(
            "PUT_ONTO_BATTLEFIELD r1, ctx.controller, #1",
            "PUT_ONTO_BATTLEFIELD r1, ctx.controller, #0",
        ))
    }
}
