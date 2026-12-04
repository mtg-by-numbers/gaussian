//! `gx-scenario::run::engine::mutant::m1_z10`: the wrong engines of the
//! M1Z-10 lane. Seam stub (SEAM-M1): the lane adds its variants, `ALL` and
//! `SCOPED` rows, `HOMES` rows and [`Hooks`] methods here, and its
//! snapshot needs in [`plan`]; no other file under `mutant/` changes.

use super::hooks::Hooks;

group! {
    M1Z10;
    /// The damage of "the player or planeswalker it's attacking" goes to
    /// the attacker's own controller: the wrong engine reads no attack
    /// target and loads the controller's seat instead (CR 120.3, 506.3,
    /// 508.1b broken).
    AttackedByHitsController,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::AttackedByHitsController,
    &["120.3", "506.3", "508.1b"],
    &["an-attacker-deals-damage-to-what-it-is-attacking"],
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
    /// A routine's assembly text as the wrong engine reads it: under
    /// [`M::AttackedByHitsController`] each `GET dst, ctx.self, #14` (the
    /// attack target of the source) is `LOAD dst, ctx.controller`.
    fn text(self, t: &str) -> Option<String> {
        if self != M::AttackedByHitsController || !t.contains(", ctx.self, #14") {
            return None;
        }
        Some(
            t.split(';')
                .map(|s| match s.trim_start().strip_prefix("GET ") {
                    Some(r) if r.ends_with(", ctx.self, #14") => {
                        let dst = r.split(',').next().unwrap_or("r0").trim();
                        format!("LOAD {dst}, ctx.controller")
                    }
                    _ => s.to_string(),
                })
                .collect::<Vec<_>>()
                .join(";"),
        )
    }
}
