//! `gx-scenario::run::engine::mutant::cr2_layouts`: the wrong engines of the
//! wave-2 `layouts` lane (faces: transform and convert, CR 701.27, 701.28).
//! Each edits the store after an action, outside `emit` (a fixture, never a
//! game), and only while one of this group's mutations is active.

use super::super::{Game, Layout};
use super::Before;
use crate::run::Refusal;
use gx_state::event::{Event, EventKind};
use gx_state::store::ObjRef;
use gx_state::zone::{self, status};
use std::any::Any;

group! {
    Cr2Layouts;
    /// An ability of a permanent that already transformed since the ability
    /// was put onto the stack transforms it again as it resolves (CR 701.27g,
    /// 701.28f).
    StaleTransformRuns,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[(M::StaleTransformRuns, &["701.27g", "701.28f"])];

impl super::hooks::Hooks for M {
    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        b: &Before,
        _saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        if self != M::StaleTransformRuns {
            return Ok(());
        }
        // Each permanent that was transformed before the action and whose
        // own ability left the stack in it flips again, as if the ability's
        // instruction were never ignored.
        let mut flips = Vec::new();
        {
            let r = g.g.regions();
            let (stack, bf) = (zone::stack(r.n), zone::battlefield(r.n));
            for (i, was) in b.slots.iter().enumerate().take(r.slots.len()) {
                let me = ObjRef {
                    slot: i as u16,
                    incarnation: was.incarnation,
                }
                .to_u32();
                let now = r.slots[i];
                if was.zone != bf
                    || now.zone != bf
                    || now.incarnation != was.incarnation
                    || was.status & status::TRANSFORMED == 0
                    || now.status & status::TRANSFORMED == 0
                {
                    continue;
                }
                let resolved = b.slots.iter().enumerate().any(|(j, a)| {
                    a.zone == stack
                        && a.stack_source == me
                        && r.slots.get(j).is_some_and(|_| zone::bit(r.free, j))
                });
                if resolved {
                    flips.push((me, u32::from(now.face == 0)));
                }
            }
        }
        for (o, face) in flips {
            g.emit(Event::new(EventKind::SetFace, 0).with_a(o).with_c(face))?;
        }
        Ok(())
    }
}
