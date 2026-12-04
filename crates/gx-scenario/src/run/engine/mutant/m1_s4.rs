//! `gx-scenario::run::engine::mutant::m1_s4`: the wrong engines of the
//! M1S-4 lane. A "your opponents can't win the game" static serves no
//! `GameOver` entry, so `WIN_GAME` ends the game as though nothing
//! prohibited it (CR 104.2b, 101.2 broken).

use super::hooks::Hooks;

group! {
    M1S4;
    /// "Your opponents can't win the game" serves no `GameOver` row: the
    /// winner's `GameOver` is not dropped (CR 104.2b, 101.2 broken).
    WinsAreNotProhibited,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::WinsAreNotProhibited,
    &["101.2", "104.2b"],
    &["a-real-card-stops-a-loss-and-a-win"],
)];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[(M::WinsAreNotProhibited, "gx-core::replace")];

/// The snapshot and hook plan of this group's wrong engine: it drops a
/// served replacement definition while the program is built, so no engine
/// snapshot is read.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::NONE
}

impl Hooks for M {}
