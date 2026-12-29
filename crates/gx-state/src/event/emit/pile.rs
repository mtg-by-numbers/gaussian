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
/// `SetFace{MERGE}.c` bit: the new component goes over the permanent (it
/// becomes the top, CR 731.2a); clear, it goes under (the bottom).
pub const MERGE_OVER: u32 = 1;
/// Component flag bits (the `fl` nibble, low two): the component is a token,
/// is face down. Bits 2 and 3 hold the commander marker.
pub const COMP_TOKEN: u8 = 0b0001;
pub const COMP_FACE_DOWN: u8 = 0b0010;
/// `ZoneMove.b` bit: bits 8..32 hold the destination the move had before a
/// replacement sent it to the command zone (`pack_dest`, 24 bits). A pile
/// component that is not a commander goes there (CR 903.9c).
pub const ORIG_DEST: u32 = 2;
/// `b` of a move redirected to the command zone, remembering `c`, the packed
/// destination it had (CR 903.9b, 903.9c); `b` itself when one is already kept.
pub const fn with_orig_dest(b: u32, c: u32) -> u32 {
    if b & ORIG_DEST != 0 {
        b
    } else {
        (b & 0xFF) | ORIG_DEST | (c & 0xFF_FFFF) << 8
    }
}
const COMP_BAD_MELD: u8 = 0b0011;
const _: () = assert!(Pile::SIZE == 48);

/// Whether `ev` asks for the two cards of a permanent in the other order, in a zone `to` that is not `bf`.
fn reversed(ev: &Event, to: u8, bf: u8) -> bool {
    ev.gone().is_none() && to != bf && ev.b & REVERSE_ORDER != 0
}

/// Packs a pile component (`card 16 | face 8 | own 4 | fl 4`).
pub const fn pack_comp(card: u16, face: u8, owner: u8, flags: u8) -> u32 {
    let hi = (((owner & 0xF) as u32) << 24) | (((flags & 0xF) as u32) << 28);
    (card as u32) | ((face as u32) << 16) | hi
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
/// The flag bits of a component ([`COMP_TOKEN`], [`COMP_FACE_DOWN`]).
pub const fn comp_flags(c: u32) -> u8 {
    (c >> 28) as u8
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
fn set_comp(sl: &mut Slot, c: u32) {
    (sl.card, sl.face, sl.cmdr) = (comp_card(c), 0, ((c >> 30) & 3) as u8);
    sl.set_owner(comp_owner(c));
    // A component that was a token leaves as one (CR 731.3, 111.7).
    if (c >> 28) as u8 & COMP_TOKEN != 0 {
        sl.status |= status::TOKEN;
    } else {
        sl.status &= !status::TOKEN;
    }
}
fn set_comp_at(p: &mut Pile, idx: usize, c: u32) {
    match idx {
        0 => p.comp_0_top = c,
        1 => p.comp_1 = c,
        2 => p.comp_2 = c,
        3 => p.comp_3 = c,
        4 => p.comp_4 = c,
        5 => p.comp_5 = c,
        6 => p.comp_6 = c,
        7 => p.comp_7 = c,
        8 => p.comp_8 = c,
        _ => p.comp_9 = c,
    }
}
fn pile_to_bytes(p: &Pile) -> [u8; Pile::SIZE] {
    let ([o0, o1, o2, o3], [r0, r1], mut b) = (p.obj.to_le_bytes(), p.refs.to_le_bytes(), [0; 48]);
    if let Some(h) = b.get_mut(..8) {
        h.copy_from_slice(&[o0, o1, o2, o3, p.len, p.flags, r0, r1]);
    }
    for (i, d) in b.as_chunks_mut::<4>().0.iter_mut().skip(2).enumerate() {
        *d = pile_comp(p, i).to_le_bytes();
    }
    b
}
fn pile_from_bytes(p: &[u8]) -> Option<Pile> {
    let (b, mut w): (&[u8; Pile::SIZE], [u32; 12]) = (p.try_into().ok()?, [0; 12]);
    for (d, &s) in w.iter_mut().zip(b.as_chunks::<4>().0) {
        *d = u32::from_le_bytes(s);
    }
    let ([obj, m, c0, c1, c2, c3, c4, c5, c6, c7, c8, c9], mut r) = (w, Pile::ZERO);
    let [len, flags, r0, r1] = m.to_le_bytes();
    (r.obj, r.len, r.flags, r.refs) = (obj, len, flags, u16::from_le_bytes([r0, r1]));
    (r.comp_0_top, r.comp_1, r.comp_2, r.comp_3, r.comp_4) = (c0, c1, c2, c3, c4);
    (r.comp_5, r.comp_6, r.comp_7, r.comp_8, r.comp_9) = (c5, c6, c7, c8, c9);
    Some(r)
}

type Extra = (u16, u32, u8, u8, u16);
type FoldRes = Result<(ObjRef, Touched), EmitError>;
type SweptBuf = [u16; MAX_COMPONENTS + 1];
pub(super) type ExtraSlots = ([u16; MAX_EXTRA], u8);
pub(super) type PilePool<'a> = (&'a mut [Pile], &'a mut [u32]);
pub(super) type PileCtx<'a, 'b> = &'a mut (PilePool<'b>, ExtraSlots);

#[derive(Clone, Copy, Default)]
pub(super) struct PileLeave(usize, u32, u8, [Extra; MAX_EXTRA]);

/// The permanent `s` is face up if the component `top` on it is (CR 731.2e); that it comes to be so
/// is no turning face up. `all` is the seats that know its card.
fn face_up_under(s: &mut Slot, top: u32, all: u8) {
    if comp_flags(top) & COMP_FACE_DOWN == 0 && s.status & status::FACE_DOWN != 0 {
        s.status &= !status::FACE_DOWN;
        (s.down, s.known) = (0, all);
    }
}

impl<B: MarkOps> Regions<'_, B> {
    fn live_pile(&self, pool: &PilePool<'_>, si: usize) -> Option<(usize, Pile)> {
        let r = usize::from(self.slots.get(si)?.pile.checked_sub(1)?);
        let p = *pool.0.get(r)?;
        let ok = !zone::bit(pool.1, r) && (2..=MAX_COMPONENTS).contains(&usize::from(p.len));
        ok.then_some((r, p))
    }
    fn save_pile(
        &mut self,
        p: &PilePool<'_>,
        (row, free, ev): (usize, bool, u16),
    ) -> Result<(), EmitError> {
        if !self.mb.is_open() {
            return Ok(());
        }
        let prior =
            p.0.get(row)
                .map(pile_to_bytes)
                .ok_or_else(|| cap(Capacity::Pile, 1, 0))?;
        self.save::<{ region::POOLS }>(pool::PILES, Pile::SIZE * row, &prior, ev)?;
        if free {
            let w = p.1.get(row / 32).copied().unwrap_or(0).to_le_bytes();
            self.save::<{ region::POOLS }>(pool::PILES_FREE, 4 * (row / 32), &w, ev)?;
        }
        Ok(())
    }
    fn meld_face(&mut self, pool: &mut PilePool<'_>, ev: &Event) -> FoldRes {
        let si = self.live(ev.a)?;
        let (sl, c1) = (*self.slots.get(si).ok_or(EmitError::Stale(ev.a))?, ev.b);
        let (own1, c1_cmdr, b) = (comp_owner(c1), ((c1 >> 30) & 3) as u8, ev.batch);
        let bad = sl.zone != zone::battlefield(self.n)
            || sl.pile != 0
            || sl.status & status::CARRIED != 0
            || usize::from(own1) >= self.n
            || own1 != sl.owner()
            || ((c1 >> 28) as u8) & COMP_BAD_MELD != 0;
        if bad {
            return Err(EmitError::BadOperand(K::SetFace));
        }
        let cp = || cap(Capacity::Pile, 1, 0);
        let row = first_set_from(pool.1, 0, pool.0.len()).ok_or_else(cp)?;
        let pid = u16::try_from(row + 1).map_err(|_| cp())?;
        // Engine point (CR 903.3b): wrong, a melded permanent drops the
        // commander status of its second component.
        let inherit =
            sl.cmdr & 3 == 0 && c1_cmdr != 0 && !crate::mutant::on("meld-drops-partner-commander");
        self.save_pile(pool, (row, true, b))?;
        self.save_slot(si, slot_at::CARD, 3, b)?;
        self.save_slot(si, slot_at::PILE, 2, b)?;
        self.save_slot(si, slot_at::TIMESTAMP, 4, b)?;
        if inherit {
            self.save_slot(si, slot_at::CMDR, 1, b)?;
        }
        self.save_header(header_at::NEXT_TS, 4, b)?;
        let ts = self.header.next_ts;
        self.header.next_ts = ts.wrapping_add(1);
        let c0 = pack_comp(sl.card, 0, sl.owner(), (sl.cmdr & 3) << 2);
        if let Some(p) = pool.0.get_mut(row) {
            *p = Pile::ZERO;
            (p.obj, p.len, p.flags, p.refs, p.comp_0_top, p.comp_1) =
                (ev.a, 2, PILE_MELD, 1, c0, c1);
        }
        zone::set_bit(pool.1, row, false);
        if let Some(s) = self.slots.get_mut(si) {
            (s.card, s.face, s.pile, s.timestamp) = (ev.c() as u16, (ev.c() >> 16) as u8, pid, ts);
            if inherit {
                s.cmdr = (s.cmdr & !3) | c1_cmdr;
            }
        }
        let t = Touched {
            slot: Some(si as u16),
            ..Default::default()
        };
        Ok((ObjRef::NONE, t))
    }
    /// `SetFace{MERGE}` (CR 731.2, 702.140b): the component `b` joins the
    /// permanent `a`, over it or under it (`c`, [`MERGE_OVER`]). The first
    /// merge allocates a pile of two; a later one grows it, up to ten (a full
    /// pile is a counted capacity stall). The permanent keeps its object,
    /// counters, attachments, controller and status; the slot shows the top
    /// component, a token exactly when the top is one and face down exactly
    /// when the top is (731.2a, 731.2c, 731.2d, 731.2e).
    fn merge_face(&mut self, pool: &mut PilePool<'_>, ev: &Event) -> FoldRes {
        let si = self.live(ev.a)?;
        let sl = *self.slots.get(si).ok_or(EmitError::Stale(ev.a))?;
        let (new, b) = (ev.b, ev.batch);
        let over = ev.c() & MERGE_OVER != 0;
        let bad = sl.zone != zone::battlefield(self.n)
            || sl.status & status::COPY != 0
            || usize::from(comp_owner(new)) >= self.n
            || ev.c() & !MERGE_OVER != 0;
        let cp = || cap(Capacity::Pile, 1, 0);
        let live = self.live_pile(pool, si);
        if bad || (sl.pile != 0 && live.is_none_or(|(_, p)| p.flags != PILE_MERGE)) {
            return Err(EmitError::BadOperand(K::SetFace));
        }
        let (row, mut p, fresh) = match live {
            Some((r, p)) => (r, p, false),
            None => {
                let r = first_set_from(pool.1, 0, pool.0.len()).ok_or_else(cp)?;
                let mut p = Pile::ZERO;
                let own = sl.owner();
                let mut fl = (sl.cmdr & 3) << 2;
                if sl.status & status::TOKEN != 0 {
                    fl |= COMP_TOKEN;
                }
                if sl.status & status::FACE_DOWN != 0 {
                    fl |= COMP_FACE_DOWN;
                }
                (p.obj, p.len, p.flags, p.refs) = (ev.a, 1, PILE_MERGE, 1);
                p.comp_0_top = pack_comp(sl.card, sl.face, own, fl);
                (r, p, true)
            }
        };
        let len = usize::from(p.len);
        if len >= MAX_COMPONENTS {
            return Err(cap(Capacity::Pile, 1, 0));
        }
        let pid = u16::try_from(row + 1).map_err(|_| cp())?;
        self.save_pile(pool, (row, fresh, b))?;
        self.save_slot(si, slot_at::CARD, 3, b)?;
        self.save_slot(si, slot_at::OWNER, 1, b)?;
        self.save_slot(si, slot_at::STATUS, 2, b)?;
        self.save_slot(si, slot_at::DOWN, 1, b)?;
        self.save_slot(si, slot_at::KNOWN, 1, b)?;
        self.save_slot(si, slot_at::PILE, 2, b)?;
        self.save_slot(si, slot_at::CMDR, 1, b)?;
        self.save_slot(si, slot_at::TIMESTAMP, 4, b)?;
        self.save_header(header_at::NEXT_TS, 4, b)?;
        let ts = self.header.next_ts;
        self.header.next_ts = ts.wrapping_add(1);
        let at = if over { 0 } else { len };
        for i in (at..len).rev() {
            let c = pile_comp(&p, i);
            set_comp_at(&mut p, i + 1, c);
        }
        set_comp_at(&mut p, at, new);
        p.len += 1;
        if let Some(w) = pool.0.get_mut(row) {
            *w = p;
        }
        zone::set_bit(pool.1, row, false);
        let top = pile_comp(&p, 0);
        let all = ((1u32 << self.n) - 1) as u8;
        let cmdr_any =
            (0..usize::from(p.len)).fold(0u8, |m, i| m | ((pile_comp(&p, i) >> 30) & 3) as u8);
        if let Some(s) = self.slots.get_mut(si) {
            (s.card, s.face, s.pile, s.timestamp) = (comp_card(top), comp_face(top), pid, ts);
            s.set_owner(comp_owner(top));
            s.cmdr = (s.cmdr & !3) | cmdr_any;
            if comp_flags(top) & COMP_TOKEN != 0 {
                s.status |= status::TOKEN;
            } else {
                s.status &= !status::TOKEN;
            }
            face_up_under(s, top, all);
        }
        let t = Touched {
            slot: Some(si as u16),
            ..Default::default()
        };
        Ok((ObjRef::NONE, t))
    }
    fn pile_swept(&self, pool: &PilePool<'_>, ev: &Event) -> (sets::Swept, SweptBuf) {
        let mut w = [0u16; MAX_COMPONENTS + 1];
        let Some(s) = crate::store::resolve(self.slots, ObjRef::from_u32(ev.a))
            .filter(|_| self.control.depth != 0)
        else {
            return (sets::Swept::Nothing, w);
        };
        let si = usize::from(s);
        let lp = self
            .live_pile(pool, si)
            .filter(|_| zone::unpack_dest(ev.c()).0 != zone::NONE);
        let Some((_, p)) = lp else {
            return (sets::Swept::One(si), w);
        };
        let (len, mut start) = (usize::from(p.len), 0usize);
        if let Some(d) = w.get_mut(1) {
            *d = s;
        }
        for dst in w.iter_mut().skip(2).take(len.saturating_sub(1)) {
            let Some(n) = first_set_from(self.free, start, self.slots.len()) else {
                return (sets::Swept::One(si), w);
            };
            (*dst, start) = (n as u16, n + 1);
        }
        (sets::Swept::Words { at: 0, count: len }, w)
    }
    #[inline(always)]
    pub(super) fn pile_opt<const PILE: bool>(
        &mut self,
        at: (usize, &MovePlan, &Event),
        ctx: Option<PileCtx<'_, '_>>,
    ) -> Result<Option<PileLeave>, EmitError> {
        ctx.filter(|_| PILE)
            .map(|c| self.pile_save(&c.0, at))
            .transpose()
    }
    #[cold]
    #[inline(never)]
    fn pile_save(
        &mut self,
        pool: &PilePool<'_>,
        at: (usize, &MovePlan, &Event),
    ) -> Result<PileLeave, EmitError> {
        let (si, plan, ev) = at;
        let (to, pos) = zone::unpack_dest(ev.c());
        let (bad, b) = (EmitError::BadOperand(K::ZoneMove), ev.batch);
        let cur = *self.slots.get(si).ok_or(MoveError::BadSlot)?;
        let (row, pile) = self.live_pile(pool, si).ok_or(bad)?;
        self.save_pile(pool, (row, pile.refs <= 1, b))?;
        let rev = pile.len == 2
            && reversed(ev, to, zone::battlefield(self.n))
            && comp_owner(pile.comp_1) == cur.owner();
        // CR 903.9c: into the command zone by 903.9b, only a component that
        // is a commander goes there; the others go where the move was going.
        let cmd = zone::kind(to, self.n) == ZoneKind::Command
            && ev.b & ORIG_DEST != 0
            && !crate::mutant::on("meld-all-components-to-command");
        let is_cmdr = |i: usize| (pile_comp(&pile, i) >> 30) & 3 != 0;
        let len = usize::from(pile.len);
        let mut order = [0usize; MAX_COMPONENTS];
        for (i, o) in order.iter_mut().enumerate() {
            *o = i;
        }
        if rev {
            order.swap(0, 1);
        }
        if cmd && let Some(p) = (0..len).find(|&k| order.get(k).is_some_and(|&i| is_cmdr(i))) {
            order.swap(0, p);
        }
        let at_ord = |k: usize| pile_comp(&pile, order.get(k).copied().unwrap_or(0));
        let mut l = PileLeave(row, at_ord(0), 0, [Default::default(); MAX_EXTRA]);
        if to == zone::NONE {
            return Ok(l);
        }
        let (orig, opos) = zone::unpack_dest(ev.b >> 8);
        let extra = leaving_extra(len);
        let (mut start, mut high) = (0usize, false);
        for j in 0..extra {
            let comp = at_ord(j + 1);
            let own = usize::from(comp_owner(comp));
            if own >= self.n {
                return Err(bad);
            }
            let s = first_set_from(self.free, start, self.slots.len())
                .ok_or_else(|| cap(Capacity::Slots, extra as u32, j as u32))?;
            if self.slots.get(s).is_none_or(|x| x.incarnation == u16::MAX) {
                return Err(incarnation_wrap());
            }
            let (dest, pos) = if cmd && (comp >> 30) & 3 == 0 {
                (orig, opos)
            } else {
                (to, pos)
            };
            let to_j = match zone::kind(dest, self.n) {
                ZoneKind::Library => zone::library(own),
                ZoneKind::Hand => zone::hand(own),
                ZoneKind::Graveyard => zone::graveyard(own),
                _ => dest,
            };
            let ht = zone::header_of(self.index, to_j).ok_or(MoveError::BadZone)?;
            let pt = self.extra_pos(plan, l.3.get(..j).unwrap_or(&[]), ht, pos);
            if self.mb.is_open() {
                let [p0, p1] = (pt as u16).to_le_bytes();
                let ord = [ORDER_INSERTED, 0, 0, 0, ht as u8, 0, p0, p1];
                self.save_slot(s, 0, SLOT_BYTES, b)?;
                self.save::<{ region::ORDER }>(s as u16, 0, &ord, b)?;
                self.save_word(pool::FREE, s / 32, b)?;
            }
            high |= s as u16 >= self.header.slot_high;
            if let Some(e) = l.3.get_mut(j) {
                *e = (s as u16, comp, to_j, ht as u8, pt as u16);
            }
            start = s + 1;
        }
        if high {
            self.save_header(header_at::SLOT_HIGH, 2, b)?;
        }
        l.2 = extra as u8;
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
    pub(super) fn pile_done<const PILE: bool>(
        &mut self,
        at: (usize, u8),
        p: Option<PileLeave>,
        ctx: Option<PileCtx<'_, '_>>,
    ) {
        if PILE && let (Some(l), Some(c)) = (p, ctx) {
            c.1 = self.pile_put(&mut c.0, at, l);
        }
    }
    /// Who knows a component of seat `own` once the pile went to zone `to`: in a library its owner,
    /// who arranges the cards out of sight (CR 401.4).
    fn pile_known(&self, to: u8, own: u8) -> u8 {
        match zone::kind(to, self.n) {
            ZoneKind::Library => zone::widen_seat(own, self.seat_facts),
            // Every seat saw which cards they are (CR 400.2).
            ZoneKind::Hand => {
                zone::known_in_hand(0, ZoneKind::Battlefield, own, self.n, self.seat_facts)
            }
            k => zone::known_after_widened(k, own, self.n, self.seat_facts),
        }
    }
    #[cold]
    #[inline(never)]
    fn pile_put(&mut self, pool: &mut PilePool<'_>, at: (usize, u8), l: PileLeave) -> ExtraSlots {
        let ((si, to), bf, turn) = (at, zone::battlefield(self.n), self.turn_plan.turn_no);
        let own = comp_owner(l.1);
        let known = self.pile_known(to, own);
        if let Some(sl) = self.slots.get_mut(si).filter(|_| to != zone::NONE) {
            set_comp(sl, l.1);
            sl.set_controller(own);
            sl.known = known;
        }
        let mut slots = [0; MAX_EXTRA];
        for (j, &(slot, comp, to_j, _, pt)) in l.3.iter().take(usize::from(l.2)).enumerate() {
            let s = usize::from(slot);
            if let Some(d) = slots.get_mut(j) {
                *d = slot;
            }
            if let Some(sl) = self.slots.get_mut(s) {
                set_comp(sl, comp);
            }
            let _ = self
                .parts()
                .move_slot(slot, zone::NONE, to_j, Pos::FromTop(pt));
            let sick = to_j == bf && turn != 0;
            if zone::kind(to_j, self.n) == ZoneKind::Library {
                let known = self.pile_known(to_j, comp_owner(comp));
                if let Some(sl) = self.slots.get_mut(s) {
                    sl.known = known;
                }
            }
            if let Some(sl) = self.slots.get_mut(s).filter(|_| sick) {
                sl.status |= status::SICK;
            }
        }
        if let Some(p) = pool.0.get_mut(l.0) {
            p.refs = p.refs.saturating_sub(1);
            if p.refs == 0 {
                *p = Pile::ZERO;
                zone::set_bit(pool.1, l.0, true);
            } else {
                p.obj = 0;
            }
        }
        (slots, l.2)
    }
}

#[inline(always)]
pub(super) fn is_pile_leave(slots: &[Slot], ev: &Event) -> bool {
    let si = ObjRef::from_u32(ev.a).slot as usize;
    ev.cause != Cause::Create as u8 && slots.get(si).is_some_and(|s| s.pile != 0)
}
#[cold]
#[inline(never)]
pub(super) fn fold_set_face_cold<G: EmitStore + ?Sized>(
    g: &mut G,
    ev: &Event,
    p: &[u16],
) -> FoldRes {
    if ev.cause == faces::face_change::MELD {
        let (mut r, mut pool) = g.regions_piles();
        return r.meld_face(&mut pool, ev);
    }
    if ev.cause == faces::face_change::MERGE {
        let (mut r, mut pool) = g.regions_piles();
        return r.merge_face(&mut pool, ev);
    }
    g.regions().fold(K::SetFace, ev, p)
}
#[cold]
#[inline(never)]
pub(super) fn fold_pile_leave<G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    ev: &Event,
    w: FacetSet,
) -> FoldRes {
    let (mut r, pool) = g.regions_piles();
    let (sw, words) = r.pile_swept(&pool, ev);
    let active = !matches!(sw, sets::Swept::Nothing);
    if active {
        r.sweep_save(sw, ev, &words)?;
    }
    let mut ctx = (pool, ([0; MAX_EXTRA], 0));
    let (obj, mut t) = r.fold_zone_move::<true>(ev, Some(&mut ctx))?;
    if active {
        t.swept = r.sweep_put(sw, ev, &words);
    }
    let wn = derived::narrow(
        K::ZoneMove,
        w,
        t.swept,
        t.combat,
        t.group,
        t.marks,
        t.shields,
    )
    .0;
    let mut dr = d.regions();
    for &s in ctx.1.0.get(..usize::from(ctx.1.1)).unwrap_or(&[]) {
        dr.set_dirty_slot(usize::from(s), wn);
    }
    Ok((obj, t))
}
#[cold]
#[inline(never)]
pub(super) fn restore(
    pool: &mut PilePool<'_>,
    f: &mut u64,
    (t, off): (u16, usize),
    p: &[u8],
) -> bool {
    let ok = if t == pool::PILES && off.is_multiple_of(Pile::SIZE) {
        pool.0
            .get_mut(off / Pile::SIZE)
            .zip(pile_from_bytes(p))
            .map(|(x, v)| *x = v)
            .is_some()
    } else if t == pool::PILES_FREE && off.is_multiple_of(4) {
        pool.1
            .get_mut(off / 4)
            .zip(<[u8; 4]>::try_from(p).ok())
            .map(|(w, v)| *w = u32::from_le_bytes(v))
            .is_some()
    } else {
        false
    };
    if ok {
        *f |= facet::PILE;
    }
    ok
}

/// How many components leave beside the first (CR 713.8: all of them).
fn leaving_extra(len: usize) -> usize {
    // Engine point (CR 713.8): wrong, only one card goes with the permanent.
    if crate::mutant::on("pile-leaves-one-card") {
        0
    } else {
        len - 1
    }
}
