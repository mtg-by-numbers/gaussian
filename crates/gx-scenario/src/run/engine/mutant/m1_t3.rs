//! `gx-scenario::run::engine::mutant::m1_t3`: the wrong compile of "this ability costs {n} less to
//! activate if an opponent controls k or more ..." (CR 601.2f, 118.7).

use super::hooks::Hooks;

group! {
    M1T3;
    /// "If an opponent controls two or more" counts what the opponents control together (CR 102.2).
    OpponentsCountedTogether,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::OpponentsCountedTogether,
    &["601.2f"],
    &["a-graveyard-ability-costs-less-if-an-opponent-controls-four-nonbasic-lands"],
)];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[(M::OpponentsCountedTogether, "gx-compile::routine::players")];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): neither a snapshot nor an `ext` hook.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::NONE
}

impl Hooks for M {}
