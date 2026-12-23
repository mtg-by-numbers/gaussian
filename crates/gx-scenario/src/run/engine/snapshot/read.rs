//! `gx-scenario::run::engine::snapshot::read`: extra object observation facts,
//! shuffle-safe handle matching (CR 400.7, D20), and priority-frame passes.

use super::{Game, Layout, ObjectRead, Refusal, StoreSlot, refused};
use gx_prog::card::{CopyLimit, Kinds};
use gx_state::store::{self, ObjRef};
use gx_state::zone::{self, status};
use gx_view::ce::part::{Program, layout};
use std::collections::{BTreeMap, BTreeSet};

impl<G: Layout> Game<G> {
    /// What keyword special action printed line `n` (from 0) of `handle` names
    /// in its current zone and state (CR 116.2b, 116.2f, 116.2h, 116.2k): a
    /// face-down-cast keyword is `TurnUp` on a face-down permanent on the
    /// battlefield and `FaceDown` otherwise. Line 1 of a face-down permanent
    /// with no ability of its own is turning it up, whatever its card (CR
    /// 708.2a, 116.2b, 701.40b).
    pub(super) fn printed_special(&mut self, handle: &str, n: usize) -> Option<super::Special> {
        let slot = self.slot_of(handle).ok()? as usize;
        let (card, down, bf) = {
            let r = self.g.regions();
            let s = *r.slots.get(slot)?;
            (
                s.card,
                s.status & status::FACE_DOWN != 0,
                s.zone == zone::battlefield(r.n),
            )
        };
        if down && bf && n == 0 && self.textless(slot) {
            return Some(super::Special::TurnUp);
        }
        let (card, face) = if down {
            (card, 0)
        } else {
            self.ability_face(slot)?
        };
        let super::Prog::Real(book) = &self.prog else {
            return None;
        };
        // A Room's printed lines are its halves' texts and their unlock
        // actions: line 2 unlocks the first half, line 4 the second (CR 709.5e).
        if gx_view::ce::part::Program::layout(&self.prog, card) == gx_view::ce::part::layout::ROOM {
            return match n {
                1 => Some(super::Special::UnlockLeft),
                3 => Some(super::Special::UnlockRight),
                _ => None,
            };
        }
        match book.printed_special(card, face, n)? {
            super::Special::FaceDown if down && bf => Some(super::Special::TurnUp),
            other => Some(other),
        }
    }

    /// Whether the object in `slot` has no activated ability and nothing
    /// attached that might give it one we do not compile (CR 113.10a).
    fn textless(&mut self, slot: usize) -> bool {
        let at = self.ability_face(slot);
        let v = gx_view::derive::Buffer::view(&*self.d);
        gx_view::act_sets::ability_at(&self.prog, &v, at, slot, 0).is_none()
            && gx_state::event::emit::attached_to(self.g.regions().slots, slot)
                .next()
                .is_none()
    }

    pub(super) fn fill_object_extras(
        &mut self,
        sl: u16,
        s: StoreSlot,
        o: &mut ObjectRead,
    ) -> Result<(), Refusal> {
        let lay = self.prog.layout(s.card);
        o.back_face = s.status & status::TRANSFORMED != 0
            || (s.face == 1 && matches!(lay, layout::TRANSFORMING | layout::MODAL));
        o.stack_ability = s.stack_source != 0;
        (o.can_be_commander, o.unlimited_copies) = self.card_deck_flags(s.card, s.status);
        if o.types & (1 << 11) != 0 {
            o.printed_loyalty = Some(self.prog.printed_loyalty(s.card, s.face)).filter(|&v| v > 0);
        } else if o.types & (1 << 1) != 0 {
            o.printed_defense = Some(self.prog.printed_defense(s.card, s.face)).filter(|&v| v > 0);
        }
        if s.stack_source == 0
            && (s.counters_0 | s.counters_1 | s.counters_2 != 0 || s.spill != zone::END)
        {
            let obj = ObjRef {
                slot: sl,
                incarnation: s.incarnation,
            };
            let kinds: Vec<_> = self.counters.iter().map(|(k, v)| (k.clone(), *v)).collect();
            for (k, id) in kinds {
                if !matches!(k.as_str(), "poison" | "rad" | "energy") {
                    match self.count_counters(obj, id) {
                        Some(0) => {}
                        Some(c) => o.counters.push((k, c)),
                        None => return Err(refused(format!("counting {k} failed"))),
                    }
                }
            }
        }
        Ok(())
    }

    fn card_deck_flags(&self, card: u16, st: u16) -> (Option<bool>, Option<bool>) {
        let f = (st & (status::TOKEN | status::COPY) == 0)
            .then(|| {
                usize::from(card)
                    .checked_sub(1)
                    .and_then(|i| self.prog.deck_facts()?.get(i))
            })
            .flatten();
        let Some(f) = f else { return (None, None) };
        let k = f.kinds;
        let cmdr = k.has(Kinds::CAN_BE_COMMANDER)
            || (k.has(Kinds::LEGENDARY)
                && (k.has(Kinds::CREATURE)
                    || k.has(Kinds::VEHICLE)
                    || k.has(Kinds::SPACECRAFT_PT)));
        (
            Some(cmdr),
            Some(matches!(f.copy_limit, CopyLimit::Any) || k.has(Kinds::BASIC)),
        )
    }

    /// Maps each live slot to its handles, resolving duplicate cards across shuffles.
    pub(in crate::run::engine) fn handles_by_slot(&mut self) -> BTreeMap<usize, Vec<String>> {
        self.follow_melds();
        let r = self.g.regions();
        let (mut by_slot, mut claimed): (BTreeMap<usize, Vec<String>>, BTreeSet<usize>) =
            Default::default();
        let mut pending = Vec::new();
        for (h, b) in &self.handles {
            if let Some(si) = store::resolve(r.slots, b.obj).map(usize::from) {
                by_slot.entry(si).or_default().push(h.clone());
                if !self.pinned_handles.contains(h) {
                    claimed.insert(si);
                }
            } else if !self.pinned_handles.contains(h) {
                pending.push((h, b.card, usize::from(b.obj.slot)));
            }
        }
        let mut rest = Vec::new();
        for (h, card, at) in pending {
            if !zone::bit(r.free, at)
                && r.slots.get(at).is_some_and(|s| s.card == card)
                && claimed.insert(at)
            {
                by_slot.entry(at).or_default().push(h.clone());
            } else {
                rest.push((h, card, at));
            }
        }
        for (h, card, at) in rest {
            let owner = (!zone::bit(r.free, at)).then(|| r.slots[at].owner());
            let find = |same: bool| {
                (0..r.slots.len()).find(|&si| {
                    !claimed.contains(&si)
                        && !zone::bit(r.free, si)
                        && r.slots[si].card == card
                        && (!same || owner.is_none_or(|o| r.slots[si].owner() == o))
                })
            };
            if let Some(si) = find(true).or_else(|| find(false)) {
                by_slot.entry(si).or_default().push(h.clone());
                claimed.insert(si);
            }
        }
        by_slot
    }

    pub(in crate::run::engine) fn priority_passes(
        &mut self,
        dec: Option<gx_core::control::Decision>,
    ) -> u8 {
        use gx_core::control::{DecisionKind, FrameKind, frame_at};
        use gx_state::store::d04_control_stack::FramePriority;
        let Some(d) = dec.filter(|d| d.kind == DecisionKind::Priority) else {
            return 0;
        };
        let r = self.g.regions();
        frame_at(r.frames, r.control.used, d.frame)
            .filter(|f| f.kind == FrameKind::Priority)
            .and_then(|f| {
                r.frames
                    .get(usize::from(f.at) + core::mem::offset_of!(FramePriority, passes))
            })
            .copied()
            .unwrap_or(0)
    }
}

/// The `Resolve` frame that a `Choose` frame at `choose_at` delivers to.
pub(in crate::run::engine) fn resolve_dest(
    frames: &[u8],
    used: u16,
    choose_at: u16,
) -> Option<gx_core::control::FrameRef> {
    use gx_core::control::{FrameKind, frame_at};
    use gx_state::store::d04_control_stack::FrameChoose;
    let choose = frame_at(frames, used, choose_at)?;
    if choose.kind != FrameKind::Choose {
        return None;
    }
    let at = usize::from(choose.at) + core::mem::offset_of!(FrameChoose, dest);
    let dest = u16::from_le_bytes(frames.get(at..at + 2)?.try_into().ok()?);
    let res = frame_at(frames, used, dest)?;
    (res.kind == FrameKind::Resolve).then_some(res)
}

/// The resolving stack object stored in a `Resolve` frame.
pub(in crate::run::engine) fn resolve_obj(
    frames: &[u8],
    res: gx_core::control::FrameRef,
) -> Option<ObjRef> {
    use gx_state::store::d04_control_stack::FrameResolve;
    let at = usize::from(res.at) + core::mem::offset_of!(FrameResolve, obj);
    let raw = u32::from_le_bytes(frames.get(at..at + 4)?.try_into().ok()?);
    Some(ObjRef::from_u32(raw))
}

/// The source slot of the resolving stack object `obj`: the spell's own slot
/// when it is a spell, or its ability source's slot when it is an ability.
pub(in crate::run::engine) fn source_slot(slots: &[StoreSlot], obj: ObjRef) -> Option<usize> {
    let s = slots.get(usize::from(obj.slot))?;
    if s.stack_source == 0 {
        Some(usize::from(obj.slot))
    } else if s.stack_source != gx_state::event::emit::SOURCELESS {
        Some(usize::from(ObjRef::from_u32(s.stack_source).slot))
    } else {
        None
    }
}
