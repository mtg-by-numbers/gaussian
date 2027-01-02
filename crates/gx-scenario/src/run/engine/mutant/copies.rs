//! `gx-scenario::run::engine::mutant::copies`: the mutations of copies (CR 707.1,
//! 707.2, 707.6, 707.10). A fixture, never a game.

use super::super::{Game, Layout};
use super::{Before, Mutation};
use gx_state::event::{Event, EventKind};
use gx_state::store::ObjRef;
use gx_state::store::d08_triggers::TrigMark;
use gx_state::zone::{self, status};

group! {
    Copies;
    /// A copy takes none of the copiable values: the card table's
    /// `CREATE_TOKEN_COPY` makes a blank token, and a resolving copy reads no
    /// value at all, so its part makes a blank object (CR 707.2).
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
    /// A token copy also takes the +1/+1 counters on the permanent it copies,
    /// so its values are no longer the copiable ones it copied (CR 707.1).
    CopyTakesCounters,
    /// A token copy keeps the creature type its original chose as it entered
    /// instead of making that choice again for itself (CR 707.6).
    CopyKeepsChoice,
}

/// The `gx_state::mutant::on` point that a variant turns on beside its fixture: a permanent that
/// enters as a copy has a built-in part, which no program's table reaches.
pub const POINTS: &[(M, &str)] = &[(M::CopyValuesLost, "entry-copy-values-lost")];

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::CopyValuesLost, &["707.2", "707.2a", "707.3", "707.8", "707.8a"]),
    (M::SpellCopyLost, &["707.10", "707.10c"]),
    (M::CopyFreesStateMark, &["603.8"]),
    (M::CopyTracksOriginal, &["707.2b"]),
    (M::CopyTakesCounters, &["707.1"]),
    (M::CopyKeepsChoice, &["707.6"]),
];

impl<G: Layout> Game<G> {
    pub(in crate::run::engine) fn copies_after(&mut self, b: &Before) {
        match self.mutation {
            Mutation::CopyFreesStateMark => self.copy_frees_state_mark(b),
            Mutation::CopyTracksOriginal => self.copy_tracks_original(b),
            Mutation::CopyTakesCounters => self.copy_takes_counters(),
            Mutation::CopyKeepsChoice => self.copy_keeps_choice(),
            _ => {}
        }
    }

    /// The battlefield token copies this group's fixtures read, each with the
    /// non-token permanent of the card it copies: `(token slot, token as
    /// `ObjRef::to_u32`, original slot)`.
    fn token_copy_pairs(&mut self) -> Vec<(usize, u32, usize)> {
        let r = self.g.regions();
        let bf = zone::battlefield(r.n);
        let orig: Vec<(u16, usize)> = r
            .slots
            .iter()
            .enumerate()
            .filter(|(j, s)| {
                !zone::bit(r.free, *j) && s.zone == bf && s.status & status::TOKEN == 0
            })
            .map(|(j, s)| (s.card, j))
            .collect();
        let mut out = Vec::new();
        for (i, tok) in r.slots.iter().enumerate() {
            if zone::bit(r.free, i) || tok.zone != bf || tok.status & status::TOKEN == 0 {
                continue;
            }
            if let Some(&(_, j)) = orig.iter().find(|&&(card, _)| card == tok.card) {
                let o = ObjRef {
                    slot: i as u16,
                    incarnation: tok.incarnation,
                };
                out.push((i, o.to_u32(), j));
            }
        }
        out
    }

    /// [`Mutation::CopyKeepsChoice`] (CR 707.6): a token copy is given the
    /// creature type the permanent with its card chose as it entered, so the
    /// copy reads the original's choice instead of its own.
    fn copy_keeps_choice(&mut self) {
        for (_, o, j) in self.token_copy_pairs() {
            let Some(ty) = gx_core::chosen::chosen_type(&mut *self.g, j) else {
                continue;
            };
            let ev = Event::new(EventKind::LinkSet, 0)
                .with_a(o)
                .with_b(u32::from(gx_core::chosen::CHOSEN_TYPE_LINK) | u32::from(ty) << 16);
            let _ = self.emit(ev);
        }
    }

    /// [`Mutation::CopyTakesCounters`] (CR 707.1): a token copy is given the
    /// +1/+1 counters the permanent with its card carries, so the token reads
    /// the original's counters as well as the copied values.
    fn copy_takes_counters(&mut self) {
        use gx_view::sba_cand::counter::{PLUS_ONE, counters_in};
        let adds: Vec<(u32, u32)> = {
            let pairs = self.token_copy_pairs();
            let r = self.g.regions();
            pairs
                .iter()
                .filter_map(|&(i, o, j)| {
                    let tok = r.slots.get(i)?;
                    let have = counters_in(r.counter_spill, tok, PLUS_ONE);
                    let want = counters_in(r.counter_spill, r.slots.get(j)?, PLUS_ONE);
                    (want > have).then_some((o, want - have))
                })
                .collect()
        };
        for (o, n) in adds {
            let ev = Event::new(EventKind::AddCounters, 0)
                .with_a(o)
                .with_c(u32::from(PLUS_ONE) | n << 8);
            let _ = self.emit(ev);
        }
    }

    /// [`Mutation::CopyTracksOriginal`] (CR 707.2b): when a non-token
    /// permanent's copiable face changes, copies that change onto live
    /// token copies of the same card outside `emit`.
    fn copy_tracks_original(&mut self, b: &Before) {
        const FACE_BITS: u16 = status::FLIPPED;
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
