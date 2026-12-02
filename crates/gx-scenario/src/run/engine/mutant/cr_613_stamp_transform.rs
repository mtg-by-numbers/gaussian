//! `gx-scenario::run::engine::mutant::cr_613_stamp_transform`: deliberately
//! wrong engines for CR 613.7g (transforming or converting a double-faced
//! permanent restamps it). Only this group's hooks run while one of its
//! mutations is active.

use super::{Before, hooks::Hooks};
use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_state::event::facet;
use std::any::Any;

group! {
    Cr613StampTransform;
    /// A double-faced permanent keeps its old timestamp when it transforms or converts (CR 613.7g).
    TransformKeepsTimestamp,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[(M::TransformKeepsTimestamp, &["613.7g"])];

impl Hooks for M {
    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        b: &Before,
        _saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        if self != M::TransformKeepsTimestamp {
            return Ok(());
        }
        let mut changed = false;
        for (i, old) in b.slots.iter().enumerate() {
            let Some(now) = g.g.regions().slots.get(i).copied() else {
                continue;
            };
            if now.zone == old.zone && now.incarnation == old.incarnation && now.face != old.face {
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
