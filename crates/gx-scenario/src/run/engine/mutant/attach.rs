//! Attachment mutations (CR 608.3c, 608.3e, 704.5p): the store broken
//! after an action, outside `emit`. The card-table ones (701.3a, 702.6a,
//! 704.5m, 704.5n, 702.16, 303.4a) live in `program`.

use super::super::{Game, Layout, refused};
use super::{Before, Mutation};
use crate::run::Refusal;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Pos};
use gx_view::ce::part::{Program, attach};

impl<G: Layout> Game<G> {
    /// Applies the attachment mutation after an action.
    pub(super) fn attach_after(&mut self, b: &Before) -> Result<(), Refusal> {
        let n = self.n();
        let none = ObjRef::NONE.to_u32();
        let (stack, bf) = (zone::stack(n), zone::battlefield(n));
        for (i, old) in b.slots.iter().enumerate() {
            let Some(now) = self.g.regions().slots.get(i).copied() else {
                continue;
            };
            match self.mutation {
                Mutation::UnattachUndone
                    if now.zone == old.zone
                        && now.incarnation == old.incarnation
                        && old.attached != none
                        && now.attached == none =>
                {
                    self.write_slot(i, |s| s.attached = old.attached);
                }
                Mutation::AuraEntersUnattached
                    if old.zone == stack && now.zone == bf && now.attached != none =>
                {
                    self.write_slot(i, |s| s.attached = none);
                }
                Mutation::IllegalAuraEnters | Mutation::AuraTargetNotRechecked
                    if old.zone == stack
                        && now.zone != bf
                        && now.zone != stack
                        && self.prog.face(now.card, now.face).attach == attach::AURA =>
                {
                    let mut r = self.g.regions();
                    r.parts()
                        .move_slot(i as u16, now.zone, bf, Pos::Bottom)
                        .map_err(|e| refused(format!("{e:?}")))?;
                }
                _ => {}
            }
        }
        Ok(())
    }
}
