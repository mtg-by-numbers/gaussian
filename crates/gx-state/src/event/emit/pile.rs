//! Pile pool ops for melded (CR 701.42, 713) and merged (CR 731) permanents
//! (11 "Data", `docs/hld/layouts/11-pile.toml`).

use super::moves::incarnation_wrap;
use super::*;
use crate::free_scan::first_set_from;
use crate::store::d11_copy_faces::Pile;
use crate::zone::ZoneKind;

pub const PILE_MELD: u8 = 1;
pub const PILE_MERGE: u8 = 2;
pub const MAX_COMPONENTS: usize = 10;
pub const MAX_EXTRA: usize = MAX_COMPONENTS - 1;
pub const REVERSE_ORDER: u32 = 1;

const COMP_BAD_MELD: u8 = 0b0011;
const _: () = assert!(Pile::SIZE == 48);

/// Packs a pile component (`card 16 | face 8 | own 4 | fl 4`).
pub const fn pack_comp(card: u16, face: u8, owner: u8, flags: u8) -> u32 {
    let lo = (card as u32) | ((face as u32) << 16);
    lo | (((owner & 0xF) as u32) << 24) | (((flags & 0xF) as u32) << 28)
}
pub const fn comp_card(c: u32) -> u16 {
    c as u16
}
pub const fn comp_face(c: u32) -> u8 {
    (c >> 16) as u8
}
pub const fn comp_owner(c: u32) -> u8 {
    ((c >> 24) & 0xF) as u8
}
/// Component `idx` (`0..10`) of `p`, or 0 past the end.
pub fn pile_comp(p: &Pile, idx: usize) -> u32 {
    let lo = [p.comp_0_top, p.comp_1, p.comp_2, p.comp_3, p.comp_4];
    let hi = [p.comp_5, p.comp_6, p.comp_7, p.comp_8, p.comp_9];
    lo.get(idx)
        .or_else(|| hi.get(idx.wrapping_sub(5)))
        .copied()
        .unwrap_or(0)
}
fn cap(what: Capacity, need: u32, free: u32) -> EmitError {
    EmitError::Capacity(CapacityExceeded { what, need, free })
}
fn pile_to_bytes(p: &Pile) -> [u8; Pile::SIZE] {
    let ([o0, o1, o2, o3], [r0, r1]) = (p.obj.to_le_bytes(), p.refs.to_le_bytes());
    let mut b = [0u8; Pile::SIZE];
    if let Some(h) = b.get_mut(..8) {
        h.copy_from_slice(&[o0, o1, o2, o3, p.len, p.flags, r0, r1]);
    }
    for (i, d) in b.as_chunks_mut::<4>().0.iter_mut().skip(2).enumerate() {
        *d = pile_comp(p, i).to_le_bytes();
    }
    b
}
fn pile_from_bytes(p: &[u8]) -> Option<Pile> {
    let b: &[u8; Pile::SIZE] = p.try_into().ok()?;
    let mut w = [0u32; 12];
    for (dst, &src) in w.iter_mut().zip(b.as_chunks::<4>().0) {
        *dst = u32::from_le_bytes(src);
    }
    let [obj, meta, c0, c1, c2, c3, c4, c5, c6, c7, c8, c9] = w;
    let [len, flags, r0, r1] = meta.to_le_bytes();
    let mut r = Pile::ZERO;
    (r.obj, r.len, r.flags, r.refs) = (obj, len, flags, u16::from_le_bytes([r0, r1]));
    (r.comp_0_top, r.comp_1, r.comp_2, r.comp_3, r.comp_4) = (c0, c1, c2, c3, c4);
    (r.comp_5, r.comp_6, r.comp_7, r.comp_8, r.comp_9) = (c5, c6, c7, c8, c9);
    Some(r)
}

type Extra = (u16, u32, u8, u8, u16);
pub(super) type ExtraSlots = ([u16; MAX_EXTRA], u8);
type LeaveRes = Result<PileLeave, EmitError>;
type LeaveOpt = Result<Option<PileLeave>, EmitError>;

#[derive(Clone, Copy, Default)]
pub(super) struct PileLeave {
    row: usize,
    first: u32,
    len: u8,
    extra: [Extra; MAX_EXTRA],
}

impl<B: MarkOps> Regions<'_, B> {
    fn live_pile(&self, si: usize) -> Option<(usize, Pile)> {
        let r = usize::from(self.slots.get(si)?.pile.checked_sub(1)?);
        let p = *self.piles.get(r)?;
        let live = !zone::bit(self.piles_free, r);
        (live && (2..=MAX_COMPONENTS).contains(&usize::from(p.len))).then_some((r, p))
    }
    fn save_pile_row(&mut self, row: usize, save_free: bool, ev: u16) -> Result<(), EmitError> {
        if !self.mb.is_open() {
            return Ok(());
        }
        let Some(prior) = self.piles.get(row).map(pile_to_bytes) else {
            return Err(cap(Capacity::Pile, 1, 0));
        };
        self.save::<{ region::POOLS }>(pool::PILES, Pile::SIZE * row, &prior, ev)?;
        if save_free {
            let w = self.piles_free.get(row / 32).copied().unwrap_or(0);
            self.save::<{ region::POOLS }>(pool::PILES_FREE, 4 * (row / 32), &w.to_le_bytes(), ev)?;
        }
        Ok(())
    }

    /// `SetFace{face_change::MELD}` (CR 701.42a, 713.5c, 713.6).
    pub(super) fn fold_meld_face(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let si = self.live(ev.a)?;
        let sl = *self.slots.get(si).ok_or(EmitError::Stale(ev.a))?;
        let comp1 = ev.b;
        let bad = sl.zone != zone::battlefield(self.n)
            || sl.pile != 0
            || sl.status & status::CARRIED != 0
            || usize::from(comp_owner(comp1)) >= self.n
            || comp_owner(comp1) != sl.owner()
            || ((comp1 >> 28) as u8) & COMP_BAD_MELD != 0;
        if bad {
            return Err(EmitError::BadOperand(K::SetFace));
        }
        let row = first_set_from(self.piles_free, 0, self.piles.len())
            .ok_or_else(|| cap(Capacity::Pile, 1, 0))?;
        let pile_id = u16::try_from(row + 1).map_err(|_| cap(Capacity::Pile, 1, 0))?;
        let (c1_cmdr, b) = (((comp1 >> 30) & 3) as u8, ev.batch);
        let inherit = sl.cmdr & 3 == 0 && c1_cmdr != 0;
        self.save_pile_row(row, true, b)?;
        self.save_slot(si, slot_at::CARD, 3, b)?;
        self.save_slot(si, slot_at::PILE, 2, b)?;
        if inherit {
            self.save_slot(si, slot_at::CMDR, 1, b)?;
        }
        self.save_header(header_at::NEXT_TS, 4, b)?;
        self.save_slot(si, slot_at::TIMESTAMP, 4, b)?;
        let ts = self.header.next_ts;
        self.header.next_ts = ts.wrapping_add(1);
        let comp0 = pack_comp(sl.card, 0, sl.owner(), (sl.cmdr & 3) << 2);
        if let Some(p) = self.piles.get_mut(row) {
            *p = Pile::ZERO;
            (p.obj, p.len, p.flags, p.refs) = (ev.a, 2, PILE_MELD, 1);
            (p.comp_0_top, p.comp_1) = (comp0, comp1);
        }
        zone::set_bit(self.piles_free, row, false);
        if let Some(s) = self.slots.get_mut(si) {
            (s.card, s.face) = ((ev.c() & 0xFFFF) as u16, ((ev.c() >> 16) & 0xFF) as u8);
            (s.pile, s.timestamp) = (pile_id, ts);
            if inherit {
                s.cmdr = (s.cmdr & !3) | c1_cmdr;
            }
        }
        Ok((
            ObjRef::NONE,
            Touched {
                slot: Some(si as u16),
                ..Default::default()
            },
        ))
    }

    /// Departing slots (`si` + spawned extras) for `sets.rs` (`COLLECT`, CR 713.8c).
    pub(super) fn pile_leave_slots(&self, si: usize) -> Option<([u16; MAX_COMPONENTS], u8)> {
        let len = usize::from(self.live_pile(si)?.1.len);
        let (mut out, mut start) = ([0u16; MAX_COMPONENTS], 0usize);
        if let Some(f) = out.first_mut() {
            *f = si as u16;
        }
        for dst in out.iter_mut().take(len).skip(1) {
            let s = first_set_from(self.free, start, self.slots.len())?;
            (*dst, start) = (s as u16, s + 1);
        }
        Some((out, len as u8))
    }

    #[inline(always)]
    pub(super) fn pile_opt(&mut self, si: usize, p: &MovePlan, ev: &Event) -> LeaveOpt {
        (ev.cause != Cause::Create as u8 && self.slots.get(si).is_some_and(|s| s.pile != 0))
            .then(|| self.pile_save(si, p, ev))
            .transpose()
    }

    /// Validates and journals a piled permanent's departure during `ZoneMove` (CR 713.8).
    #[cold]
    #[inline(never)]
    fn pile_save(&mut self, si: usize, plan: &MovePlan, ev: &Event) -> LeaveRes {
        let ((to, pos), bad, batch) = (
            zone::unpack_dest(ev.c()),
            EmitError::BadOperand(K::ZoneMove),
            ev.batch,
        );
        let cur = *self.slots.get(si).ok_or(MoveError::BadSlot)?;
        let (row, pile) = self.live_pile(si).ok_or(bad)?;
        self.save_pile_row(row, pile.refs <= 1, batch)?;
        let rev = pile.len == 2
            && to != zone::battlefield(self.n)
            && ev.b & REVERSE_ORDER != 0
            && comp_owner(pile.comp_1) == cur.owner();
        let mut l = PileLeave::default();
        (l.row, l.first) = (row, if rev { pile.comp_1 } else { pile.comp_0_top });
        if to == zone::NONE {
            return Ok(l);
        }
        let (extra, mut start, mut high) = (usize::from(pile.len - 1), 0usize, false);
        for j in 0..extra {
            let comp = pile_comp(&pile, if rev { 0 } else { j + 1 });
            let own = usize::from(comp_owner(comp));
            if own >= self.n {
                return Err(bad);
            }
            let s = first_set_from(self.free, start, self.slots.len())
                .ok_or_else(|| cap(Capacity::Slots, extra as u32, j as u32))?;
            if self.slots.get(s).is_none_or(|x| x.incarnation == u16::MAX) {
                return Err(incarnation_wrap());
            }
            let to_j = match zone::kind(to, self.n) {
                ZoneKind::Library => zone::library(own),
                ZoneKind::Hand => zone::hand(own),
                ZoneKind::Graveyard => zone::graveyard(own),
                _ => to,
            };
            let ht = zone::header_of(self.index, to_j).ok_or(MoveError::BadZone)?;
            let pt = self.extra_pos(plan, l.extra.get(..j).unwrap_or(&[]), ht, pos);
            if self.mb.is_open() {
                self.save_slot(s, 0, SLOT_BYTES, batch)?;
                let [p0, p1] = (pt as u16).to_le_bytes();
                let rec = [ORDER_INSERTED, 0, 0, 0, ht as u8, 0, p0, p1];
                self.save::<{ region::ORDER }>(s as u16, 0, &rec, batch)?;
                self.save_word(pool::FREE, s / 32, batch)?;
            }
            high |= s as u16 >= self.header.slot_high;
            if let Some(e) = l.extra.get_mut(j) {
                *e = (s as u16, comp, to_j, ht as u8, pt as u16);
            }
            start = s + 1;
        }
        if high {
            self.save_header(header_at::SLOT_HIGH, 2, batch)?;
        }
        l.len = extra as u8;
        Ok(l)
    }
    fn extra_pos(&self, plan: &MovePlan, prev: &[Extra], ht: usize, pos: Pos) -> usize {
        let same = prev.iter().filter(|e| usize::from(e.3) == ht).count();
        let base = self.zones.get(ht).map_or(0, |z| usize::from(z.len));
        let len = base.saturating_sub(usize::from(plan.hf == Some(ht)))
            + usize::from(plan.ht == Some(ht))
            + same;
        match (plan.ht == Some(ht), pos) {
            (_, Pos::Bottom) => len,
            (true, Pos::Top | Pos::FromTop(_)) => (plan.pt + 1 + same).min(len),
            (false, Pos::Top) => same.min(len),
            (false, Pos::FromTop(k)) => (usize::from(k) + same).min(len),
        }
    }
    #[inline(always)]
    pub(super) fn pile_done(&mut self, si: usize, to: u8, p: Option<PileLeave>) -> ExtraSlots {
        p.map_or(([0; MAX_EXTRA], 0), |l| self.pile_put(si, to, l))
    }
    #[cold]
    #[inline(never)]
    fn pile_put(&mut self, si: usize, to: u8, l: PileLeave) -> ExtraSlots {
        let set_comp = |sl: &mut Slot, c: u32| {
            (sl.card, sl.face, sl.cmdr) = (comp_card(c), 0, ((c >> 30) & 3) as u8);
            sl.set_owner(comp_owner(c));
        };
        if to != zone::NONE
            && let Some(sl) = self.slots.get_mut(si)
        {
            set_comp(sl, l.first);
            let own = comp_owner(l.first);
            sl.set_controller(own);
            sl.known = zone::known_after(zone::kind(to, self.n), own, self.n);
        }
        let mut slots = [0u16; MAX_EXTRA];
        for (j, &(slot, comp, to_j, _, pt)) in l.extra.iter().take(usize::from(l.len)).enumerate() {
            if let Some(d) = slots.get_mut(j) {
                *d = slot;
            }
            let s = usize::from(slot);
            if let Some(sl) = self.slots.get_mut(s) {
                set_comp(sl, comp);
            }
            let _ = self
                .parts()
                .move_slot(slot, zone::NONE, to_j, Pos::FromTop(pt));
            self.mark_sick(s, to_j);
        }
        if let Some(p) = self.piles.get_mut(l.row) {
            p.refs = p.refs.saturating_sub(1);
            if p.refs == 0 {
                *p = Pile::ZERO;
                zone::set_bit(self.piles_free, l.row, true);
            } else {
                p.obj = 0;
            }
        }
        (slots, l.len)
    }
}

/// Marks `t.slot` and any extra slots spawned by a pile departure dirty.
pub(super) fn mark_slots(dr: &mut DerivedRegions<'_>, t: &Touched, w: FacetSet) {
    if let Some(s) = t.slot {
        dr.set_dirty_slot(usize::from(s), w);
    }
    for &s in t.extra_slots.get(..usize::from(t.extra_len)).unwrap_or(&[]) {
        dr.set_dirty_slot(usize::from(s), w);
    }
}

/// Rollback of a `PILES` or `PILES_FREE` pool record.
pub(super) fn restore<B: MarkOps>(
    r: &mut Regions<'_, B>,
    f: &mut FacetSet,
    at: (u16, usize),
    p: &[u8],
) -> bool {
    let (target, off) = at;
    if target == pool::PILES && off.is_multiple_of(Pile::SIZE) {
        let (Some(x), Some(v)) = (r.piles.get_mut(off / Pile::SIZE), pile_from_bytes(p)) else {
            return false;
        };
        *x = v;
    } else if target == pool::PILES_FREE && off.is_multiple_of(4) {
        let (Some(w), Ok(v)) = (r.piles_free.get_mut(off / 4), <[u8; 4]>::try_from(p)) else {
            return false;
        };
        *w = u32::from_le_bytes(v);
    } else {
        return false;
    }
    *f |= facet::PILE;
    true
}
