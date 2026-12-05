//! `gx-scenario::run::engine::mutant::m1_l19`: the wrong engines of the
//! M1L-19 lane. Seam stub (SEAM-M1): the lane adds its variants, `ALL` and
//! `SCOPED` rows, `HOMES` rows and [`Hooks`] methods here, and its
//! snapshot needs in [`plan`]; no other file under `mutant/` changes.

use super::hooks::Hooks;

group! {
    M1L19;
    /// The object a move made is read as the object it was: a loop over the
    /// graveyard for the card the source became moves the dead `ctx.self`
    /// instead, and a counter put on what a return made goes on the old
    /// reference held in the copy register (CR 400.7, 603.6e broken).
    BecameIsTheOldObject,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::BecameIsTheOldObject,
    &["603.6e", "400.7"],
    &[
        "a-dies-trigger-finds-the-card-in-the-graveyard",
        "a-return-gives-counters-to-the-permanent-it-made",
    ],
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
    /// [`M::BecameIsTheOldObject`] a `MOVE r0` moves `ctx.self` and an
    /// `ADD_COUNTERS r0` puts its counters on `r1`, the old reference.
    fn text(self, t: &str) -> Option<String> {
        Some(
            t.split(';')
                .map(|s| {
                    let s = s.trim_start();
                    if s.starts_with("MOVE r0,") {
                        s.replacen("MOVE r0,", "MOVE ctx.self,", 1)
                    } else if s.starts_with("ADD_COUNTERS r0,") {
                        s.replacen("ADD_COUNTERS r0,", "ADD_COUNTERS r1,", 1)
                    } else {
                        s.to_string()
                    }
                })
                .collect::<Vec<_>>()
                .join(";"),
        )
    }
}
