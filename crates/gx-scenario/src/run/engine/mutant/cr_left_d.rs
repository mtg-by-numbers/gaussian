// group: CrLeftD + HOMES + SCOPED + POINTS + PLAN
//! `gx-scenario::run::engine::mutant::cr_left_d`: a wrong engine of its own
//! for ids the earlier #4806 batches left (CR 404.2, 405.5,
//! 505.1, 611.2a). Each variant breaks one thing the rule says and nothing
//! else the scenario cites. Engine points sit in `gx-core` and `gx-view`
//! behind `gx_state::mutant::on("name")` (debug builds only); the graveyard
//! break runs in the `after` hook.

use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_state::zone;

group! {
    CrLeftD;
    /// A graveyard is reversed whenever a card is put into it: its order is
    /// changed by the game (wrong, CR 404.2).
    PileReversedOnEntry,
    /// With an empty stack the step ends before the last seat has passed
    /// (wrong, CR 405.5).
    EmptyStackEndsEarly,
    /// A turn in which a creature attacked has no second main phase (wrong,
    /// CR 505.1).
    NoMain2AfterAttack,
    /// An effect with no stated duration ends at cleanup (wrong, CR 611.2a).
    UntimedEffectEndsAtCleanup,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::EmptyStackEndsEarly, "empty-stack-ends-before-last-pass"),
    (M::NoMain2AfterAttack, "main2-dropped-after-attack"),
    (M::UntimedEffectEndsAtCleanup, "indefinite-effect-ends-at-cleanup"),
];

/// No row is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong engine, its one CR id and the scenario stems it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::PileReversedOnEntry, &["404.2"], &["a-graveyard-keeps-its-order"]),
    (M::EmptyStackEndsEarly, &["405.5"], &["an-empty-stack-ends-the-step-only-when-all-four-pass"]),
    (M::NoMain2AfterAttack, &["505.1"], &["a-second-main-phase-follows-an-attack"]),
    (
        M::UntimedEffectEndsAtCleanup,
        &["611.2a"],
        &["an-effect-with-no-duration-outlasts-the-turn"],
    ),
];

/// The module each wrong engine breaks (the rule-map Home column).
pub const HOMES: &[(M, &str)] = &[
    (M::PileReversedOnEntry, "gx-view::seat_view"),
    (M::EmptyStackEndsEarly, "gx-core::control::priority"),
    (M::NoMain2AfterAttack, "gx-core::control::turn"),
    (M::UntimedEffectEndsAtCleanup, "gx-view::ce"),
];

/// The `after` hook reads the slots as they were.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::ext(true, false, false)
}

impl super::hooks::Hooks for M {
    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        b: &super::Before,
        _saved: Option<&dyn std::any::Any>,
    ) -> Result<(), Refusal> {
        let n = g.n();
        if self == M::PileReversedOnEntry {
            for seat in 0..n {
                let z = zone::graveyard(seat);
                let was = b.slots.iter().filter(|x| x.zone == z).count();
                let r = g.g.regions();
                let Some(h) = zone::header_of(r.index, z) else {
                    continue;
                };
                let (st, len) = (r.zones[h].start as usize, r.zones[h].len as usize);
                if len > was
                    && let Some(seg) = r.order.get_mut(st..st + len)
                {
                    seg.reverse();
                }
            }
        }
        Ok(())
    }
}
