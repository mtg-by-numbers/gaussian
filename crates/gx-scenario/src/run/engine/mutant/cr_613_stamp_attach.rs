//! `gx-scenario::run::engine::mutant::cr_613_stamp_attach`: deliberately wrong
//! engines for CR 613.7e (attaching restamps an Aura, Equipment or
//! Fortification). Only this group's hooks run while one of its mutations is
//! active.

use super::{Before, hooks::Hooks};
use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_state::event::facet;
use gx_state::store::ObjRef;
use std::any::Any;

group! {
    Cr613StampAttach;
    /// An attachment keeps its old timestamp when it becomes attached (CR 613.7e).
    AttachKeepsTimestamp,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[(M::AttachKeepsTimestamp, &["613.7e"])];

impl Hooks for M {
    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        b: &Before,
        _saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        if self != M::AttachKeepsTimestamp {
            return Ok(());
        }
        let none = ObjRef::NONE.to_u32();
        let mut changed = false;
        for (i, old) in b.slots.iter().enumerate() {
            let Some(now) = g.g.regions().slots.get(i).copied() else {
                continue;
            };
            if now.zone == old.zone
                && now.incarnation == old.incarnation
                && now.attached != old.attached
                && now.attached != none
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
