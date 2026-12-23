//! `gx-scenario::run::engine::snapshot::printed`: what a printed-ability line
//! of an object names now (docs/compliance.md "Driving").

use super::*;

impl<G: Layout> Game<G> {
    pub(super) fn printed_ability(
        &mut self,
        handle: &str,
        n: usize,
        producing: Option<u8>,
    ) -> super::super::Printed {
        use super::super::Printed;
        let Some((slot, cf)) = self
            .slot_of(handle)
            .ok()
            .and_then(|s| self.ability_face(s as usize).map(|cf| (s as usize, cf)))
        else {
            return Printed::Missing;
        };
        let chosen = gx_core::chosen::chosen_colour(&mut *self.g, slot);
        let v = self.d.view();
        let got = super::super::oracle::printed::select_printed(
            &self.prog, &v, slot, cf, n, chosen, producing,
        );
        // An object with something attached, and no grant from it, may hold one we do not compile:
        // no such line is then a gap of ours, not an illegal activation
        // (CR 113.10a).
        let held = gx_state::event::emit::attached_to(self.g.regions().slots, slot)
            .next()
            .is_some();
        let granted = gx_view::chars::grants_at(v.chars, slot).1 != 0;
        if got == Printed::Absent && held && !granted {
            return Printed::Missing;
        }
        got
    }
}
