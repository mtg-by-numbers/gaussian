//! `gx-scenario::run::engine::mutant::m1_t10`: the wrong engines of the
//! M1T-10 lane. Seam stub (SEAM-M1): the lane adds its variants, `ALL` and
//! `SCOPED` rows, `HOMES` rows and [`Hooks`] methods here, and its
//! snapshot needs in [`plan`]; no other file under `mutant/` changes.

use super::super::{Game, Layout};
use super::Before;
use super::hooks::Hooks;
use crate::run::Refusal;
use gx_state::zone::{self, status};
use std::any::Any;

group! {
    M1T10;
    /// A card hidden with Hideaway is public: every seat may look at it
    /// (CR 406.3a, 702.75a).
    HideawayFaceUp,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::HideawayFaceUp,
    &["702.75a", "607.2a", "305.2", "305.3", "400.7"],
    &[
        "hideaway-plays-the-hidden-card",
        "hideaway-plays-a-hidden-land",
        "hideaway-link-dies-with-the-source",
    ],
)];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[(M::HideawayFaceUp, "gx-core::exec")];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): the `after` hook only.
pub(super) const fn plan(m: M) -> super::HookPlan {
    match m {
        M::HideawayFaceUp => super::HookPlan::ext(false, false, false),
    }
}

impl Hooks for M {
    /// CR 406.3a, 702.75a broken: a face-down card in exile is known to
    /// every seat.
    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        _b: &Before,
        _saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        if self == M::HideawayFaceUp {
            let n = g.n();
            let all = ((1u32 << n) - 1) as u8;
            let slots = g.g.regions().slots.len();
            for si in 0..slots {
                let down = g.g.regions().slots.get(si).is_some_and(|s| {
                    s.zone == zone::exile(n) && s.status & status::FACE_DOWN != 0
                });
                if down {
                    g.write_slot(si, |s| s.known = all);
                }
            }
        }
        Ok(())
    }
}
