//! `gx-scenario::run::engine::mutant::cr_613_stamp_face`: deliberately wrong
//! engines for CR 613.7f (turning a permanent face up or face down restamps
//! it). Only this group's hooks run while one of its mutations is active.

use super::{Before, hooks::Hooks};
use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_state::event::facet;
use gx_state::zone::status;
use std::any::Any;

group! {
    Cr613StampFace;
    /// A permanent keeps its old timestamp when it turns face up or face down (CR 613.7f).
    FaceTurnKeepsTimestamp,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[(M::FaceTurnKeepsTimestamp, &["613.7f"])];

impl Hooks for M {
    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        b: &Before,
        _saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        if self != M::FaceTurnKeepsTimestamp {
            return Ok(());
        }
        let mut changed = false;
        for (i, old) in b.slots.iter().enumerate() {
            let Some(now) = g.g.regions().slots.get(i).copied() else {
                continue;
            };
            if now.zone == old.zone
                && now.incarnation == old.incarnation
                && ((now.status ^ old.status) & status::FACE_DOWN != 0)
            {
                g.write_slot(i, |s| s.timestamp = old.timestamp);
                changed = true;
            }
        }
        if changed {
            g.touched(None, None, facet::CE);
        }
        Ok(())
    }
}
