//! `gx-scenario::run::engine::commander`: the `commander` setup line and
//! commander handles (CR 903.3; 16 "Grammar").

use super::{Bound, CoreEngine, Either, Game, Layout, refused};
use crate::dsl::Zone;
use crate::run::Refusal;
use gx_state::event::Event;
use gx_state::store::ObjRef;
use gx_state::zone;
use gx_view::ce::part::Program;

impl CoreEngine {
    /// Pins a fresh handle to the current live object at `slot` (a created
    /// token or stack ability); returns `false` when `slot` is free or no game
    /// is loaded.
    pub fn bind_slot(&mut self, handle: &str, slot: usize) -> bool {
        match &mut self.game {
            Some(Either::N2(g)) => g.bind_slot(handle, slot),
            Some(Either::N4(g)) => g.bind_slot(handle, slot),
            Some(Either::N8(g)) => g.bind_slot(handle, slot),
            None => false,
        }
    }

    /// Battlefield token slots that no live handle currently points to, in
    /// zone order (CR 111.1).
    pub fn unbound_tokens(&mut self) -> Vec<usize> {
        match &mut self.game {
            Some(Either::N2(g)) => g.unbound_tokens(),
            Some(Either::N4(g)) => g.unbound_tokens(),
            Some(Either::N8(g)) => g.unbound_tokens(),
            None => Vec::new(),
        }
    }
}

impl<G: Layout> Game<G> {
    /// A commander into zone `z` (the command zone unless the line names
    /// another) with marker `k`: 1 for a seat's first commander, 2 for its
    /// second (CR 903.3, 702.124; glossary `cmdr`). The marker is a
    /// `Designate` with `designation::COMMANDER` through `emit`, which also
    /// records the card in the owner's `cmd_card` (13, D20). `chosen` is the
    /// colour its line chose before the game (CR 903.4b), 0 for none.
    pub(super) fn commander(
        &mut self,
        owner: u8,
        name: &str,
        handle: Option<&str>,
        k: u8,
        z: Zone,
        chosen: u8,
    ) -> Result<(), Refusal> {
        if k > 2 {
            return Err(refused(format!(
                "p{} has more than two commanders",
                owner + 1
            )));
        }
        let to = self.zone_number(z, owner as usize);
        let b = self.create(owner, to, name)?;
        self.mark_commander(owner, b, handle, k, chosen)
    }

    /// Marks an already-created card `b` as `owner`'s `k`-th commander
    /// (CR 903.3, 903.4b) and binds `handle` as a commander handle.
    pub(super) fn mark_commander(
        &mut self,
        owner: u8,
        b: super::Bound,
        handle: Option<&str>,
        k: u8,
        chosen: u8,
    ) -> Result<(), Refusal> {
        if k > 2 {
            return Err(refused(format!(
                "p{} has more than two commanders",
                owner + 1
            )));
        }
        // The commander's identity joins its owner's (CR 903.4, 903.4b): the
        // def's colours and the colour it chose before the game, as
        // `gx-core::control::commander::start_chosen` writes them when the
        // game is built.
        let identity = self.prog.face(b.card, 0).colours | chosen;
        let mark = Event::new(gx_state::event::EventKind::Designate, 0)
            .with_a(b.obj.to_u32())
            .with_c(
                u32::from(gx_state::event::designation::COMMANDER)
                    | u32::from(k) << 8
                    | u32::from(identity & 0x1f) << 16,
            );
        self.emit(mark)?;
        if let Some(h) = handle {
            self.handles.insert(h.to_string(), b);
            self.cmdr_handles.push(h.to_string());
        }
        Ok(())
    }

    /// Re-binds each handle in `names` to its card's object now, so a later
    /// action names the card wherever it moved (CR 903.3 for commanders;
    /// fixture aliases in the compliance adapter).
    fn rebind_named(&mut self, names: &[String]) {
        for h in names {
            let Some(si) = self.follow(h) else {
                continue;
            };
            let inc = self.g.regions().slots.get(si).map(|s| s.incarnation);
            if let (Some(incarnation), Some(b)) = (inc, self.handles.get_mut(h)) {
                b.obj = ObjRef {
                    slot: si as u16,
                    incarnation,
                };
            }
        }
    }

    /// Re-binds each commander handle to its card's object now (CR 903.3:
    /// the commander is the card in every zone), so a later action names it.
    pub(super) fn rebind_commanders(&mut self) {
        let names = self.cmdr_handles.clone();
        self.rebind_named(&names);
    }

    /// Re-binds every handle to its card's current object (CR 400.7), for
    /// harnesses whose aliases name the physical card across zone changes.
    pub(super) fn rebind_handles(&mut self) {
        self.follow_melds();
        let mut names: Vec<String> = self.handles.keys().cloned().collect();
        names.retain(|h| !self.became_a_part(h));
        self.rebind_named(&names);
    }

    /// Pins `handle` to the live object currently at `slot` (a created token or
    /// stack ability), so it resolves only while that exact object stays live.
    pub(super) fn bind_slot(&mut self, handle: &str, slot: usize) -> bool {
        let r = self.g.regions();
        if slot >= r.slots.len() || zone::bit(r.free, slot) {
            return false;
        }
        let s = r.slots[slot];
        let obj = ObjRef {
            slot: slot as u16,
            incarnation: s.incarnation,
        };
        let key = handle.to_string();
        self.handles
            .insert(key.clone(), Bound { obj, card: s.card });
        self.pinned_handles.insert(key);
        true
    }

    pub(super) fn unbound_tokens(&mut self) -> Vec<usize> {
        let r = self.g.regions();
        let bf = zone::battlefield(r.n);
        let seg = zone::segment(r.order, r.zones, r.index, bf);
        let mut out: Vec<usize> = seg
            .iter()
            .map(|&sl| usize::from(sl))
            .filter(|&si| {
                let s = r.slots[si];
                s.status & zone::status::TOKEN != 0
                    && !self.handles.values().any(|b| {
                        usize::from(b.obj.slot) == si && b.obj.incarnation == s.incarnation
                    })
            })
            .collect();
        out.sort_unstable();
        out
    }
}
