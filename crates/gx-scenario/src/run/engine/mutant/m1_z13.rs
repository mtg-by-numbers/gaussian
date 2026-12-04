//! `gx-scenario::run::engine::mutant::m1_z13`: the wrong engines of the
//! M1Z-13 lane. Seam stub (SEAM-M1): the lane adds its variants, `ALL` and
//! `SCOPED` rows, `HOMES` rows and [`Hooks`] methods here, and its
//! snapshot needs in [`plan`]; no other file under `mutant/` changes.

use super::hooks::Hooks;

group! {
    M1Z13;
    /// The test of the event's object against a filter never holds: every
    /// `TEST` of a routine loads 0, so "if that land is a Plains" reads
    /// the land as no Plains (CR 603.2, 608.2h broken).
    EventSubjectNeverMatches,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::EventSubjectNeverMatches,
    &["603.2", "608.2h"],
    &["a-landfall-trigger-asks-whether-the-land-was-a-plains"],
)];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): every snapshot and both `ext` hooks until the lane
/// narrows it.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {
    /// A routine's assembly text as the wrong engine reads it: under
    /// [`M::EventSubjectNeverMatches`] each `TEST dst, ...` is `LOAD dst, #0`.
    fn text(self, t: &str) -> Option<String> {
        if self != M::EventSubjectNeverMatches {
            return None;
        }
        Some(
            t.split(';')
                .map(|s| match s.trim_start().strip_prefix("TEST ") {
                    Some(r) => {
                        let dst = r.split(',').next().unwrap_or("r0").trim();
                        format!("LOAD {dst}, #0")
                    }
                    None => s.to_string(),
                })
                .collect::<Vec<_>>()
                .join(";"),
        )
    }
}
