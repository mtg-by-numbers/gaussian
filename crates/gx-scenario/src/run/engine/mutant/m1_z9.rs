//! `gx-scenario::run::engine::mutant::m1_z9`: the wrong engines of the
//! M1Z-9 lane. Seam stub (SEAM-M1): the lane adds its variants, `ALL` and
//! `SCOPED` rows, `HOMES` rows and [`Hooks`] methods here, and its
//! snapshot needs in [`plan`]; no other file under `mutant/` changes.

use super::hooks::Hooks;

group! {
    M1Z9;
    /// The count of permanents tapped as an effect resolves is one too many
    /// for each: the wrong engine adds 2 where the routine adds 1 per tap,
    /// so the number the rest of the body reads is wrong (CR 701.26a,
    /// 118.12 broken).
    TapCountOffByOne,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::TapCountOffByOne,
    &["701.26a", "118.12"],
    &["tap-any-number-then-gain-by-the-number-tapped"],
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
    /// [`M::TapCountOffByOne`] the count of a "tap any number" pick (a
    /// `CHOOSE_OBJS`, a `COUNT_SET` into `r0`, a `TAP`) is one too many: the
    /// batch brackets become an `ADD` of 1 and a no-op, so no op moves.
    fn text(self, t: &str) -> Option<String> {
        if self != M::TapCountOffByOne || !t.contains("CHOOSE_OBJS") || !t.contains("TAP r") {
            return None;
        }
        Some(
            t.replace("BATCH_OPEN", "ADD r0, r0, #1")
                .replace("BATCH_CLOSE", "ADD r7, r7, #0"),
        )
    }
}
