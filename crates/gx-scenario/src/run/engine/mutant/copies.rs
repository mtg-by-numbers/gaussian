//! `gx-scenario::run::engine::mutant::copies`: the mutations of copies (CR 707.2, 707.10).
//! A fixture, never a game.

use super::super::{Game, Layout};
use super::{Before, Mutation};
use gx_state::event::EventKind;
use gx_state::store::d08_triggers::TrigMark;
use gx_state::zone::{self, status};

group! {
    Copies;
    /// A token copy takes none of the copiable values: the card table's
    /// `CREATE_TOKEN_COPY` makes a blank token (CR 707.2).
    CopyValuesLost,
    /// A spell copy is never made: the card table's `COPY_STACK_OBJECT`
    /// does nothing (CR 707.10, 707.10c).
    SpellCopyLost,
    /// Popping a copy of a state trigger clears the original's `on_stack`
    /// mark while the original is still on the stack (CR 603.8, 707.10).
    CopyFreesStateMark,
    /// A token copy tracks later changes to its original's copiable values
    /// instead of keeping the snapshot taken when it was copied (CR 707.2b).
    CopyTracksOriginal,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::CopyValuesLost, &["707.2", "707.2a", "707.3", "707.8", "707.8a"]),
    (M::SpellCopyLost, &["707.10", "707.10c"]),
    (M::CopyFreesStateMark, &["603.8"]),
    (M::CopyTracksOriginal, &["707.2b"]),
];

impl<G: Layout> Game<G> {
    pub(in crate::run::engine) fn copies_after(&mut self, b: &Before) {
        match self.mutation {
            Mutation::CopyFreesStateMark => self.copy_frees_state_mark(b),
            Mutation::CopyTracksOriginal => self.copy_tracks_original(b),
            _ => {}
        }
    }

    /// [`Mutation::CopyTracksOriginal`] (CR 707.2b): when a non-token
    /// permanent's copiable face changes, copies that change onto live
    /// token copies of the same card outside `emit`.
    fn copy_tracks_original(&mut self, b: &Before) {
        const FACE_BITS: u16 = status::TRANSFORMED | status::FLIPPED;
        let updates: Vec<(usize, u8, u16)> = {
            let r = self.g.regions();
            let bf = zone::battlefield(r.n);
            let mut changed: Vec<(u16, u8, u16)> = Vec::new();
            for (i, (was, is)) in b.slots.iter().zip(r.slots.iter()).enumerate() {
                if zone::bit(r.free, i) || is.zone != bf || is.status & status::TOKEN != 0 {
                    continue;
                }
                if was.face != is.face || (was.status ^ is.status) & FACE_BITS != 0 {
                    changed.push((is.card, is.face, is.status & FACE_BITS));
                }
            }
            if changed.is_empty() {
                return;
            }
            r.slots
                .iter()
                .enumerate()
                .filter_map(|(i, s)| {
                    if zone::bit(r.free, i) || s.zone != bf || s.status & status::TOKEN == 0 {
                        return None;
                    }
                    let &(_, face, bits) = changed.iter().find(|&&(card, _, _)| card == s.card)?;
                    Some((i, face, bits))
                })
                .collect()
        };
        for (si, face, bits) in updates {
            self.write_slot(si, |s| {
                s.face = face;
                s.status = (s.status & !FACE_BITS) | bits;
                let patch = gx_view::ce::part::copy_val::patch(s.base);
                s.base = gx_view::ce::part::copy_val::pack(s.card, face, patch);
            });
        }
    }

    /// [`Mutation::CopyFreesStateMark`] (CR 603.8, 707.10): clears a state
    /// trigger's `on_stack` mark outside `emit` after a copy of its ability
    /// leaves the stack (and when an uncopied state trigger sits alone on the
    /// stack, so the non-copy 603.8 scenario also kills it).
    fn copy_frees_state_mark(&mut self, b: &Before) {
        let r = self.g.regions();
        let stack = zone::stack(r.n);
        let mut clear: Vec<(u32, u16)> = Vec::new();
        for (was, is) in b.slots.iter().zip(r.slots.iter()) {
            if was.zone == stack
                && is.zone != stack
                && was.status & status::COPY != 0
                && was.stack_source != 0
            {
                clear.push((was.stack_source, was.stack_ability));
            }
        }
        if clear.is_empty() {
            let seg = zone::segment(r.order, r.zones, r.index, stack);
            if seg.len() == 1
                && let Some(sl) = r.slots.get(usize::from(seg[0]))
                && sl.stack_source != 0
                && sl.status & status::COPY == 0
                && self.log.of(EventKind::CopyStack as u8) == 0
            {
                clear.push((sl.stack_source, sl.stack_ability));
            }
        }
        if clear.is_empty() {
            return;
        }
        for (i, m) in r.trig_records.iter_mut().enumerate() {
            let free = r
                .trig_free
                .get(i / 32)
                .is_some_and(|w| w & (1 << (i % 32)) != 0);
            if free || m.on_stack() == 0 {
                continue;
            }
            if clear.contains(&(m.source, m.ability)) {
                if m.last_turn() == 0 {
                    *m = TrigMark::ZERO;
                    if let Some(w) = r.trig_free.get_mut(i / 32) {
                        *w |= 1 << (i % 32);
                    }
                } else {
                    m.set_on_stack(0);
                }
            }
        }
        // The write is outside `emit`: bump `PENDING` as `emit` would, so the
        // state-check stamp (08 "Algorithms") sees the freed mark.
        gx_view::derive::Buffer::parts(&mut *self.d)
            .dr
            .bump(gx_state::event::facet::PENDING);
    }
}
