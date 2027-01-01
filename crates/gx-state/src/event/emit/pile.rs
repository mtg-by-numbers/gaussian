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
/// `SetFace{MERGE}.c` bit: the new component goes over the permanent (it
/// becomes the top, CR 731.2a); clear, it goes under (the bottom).
pub const MERGE_OVER: u32 = 1;
/// `SetFace{MERGE}.c` bit: what a copy effect on the permanent alone makes it merges too, for the effect goes on
/// and ends later (CR 613.2a, 731.2a).
pub const MERGE_COPIES: u32 = 2;
/// `SetFace{MERGE}.c`: `over`, the patch of the spell that merges, a copy with exceptions (CR 707.10), and the
/// copy effect whose values the permanent has, its `ce` row plus one (CR 613.2a), 0 for none.
pub const fn merge_operand(over: bool, patch: u8, copy: u16) -> u32 {
    (over as u32 * MERGE_OVER) | ((patch as u32) << 8) | ((copy as u32) << 16)
}
/// Component flag bits (the `fl` nibble, low two): the component is a token,
/// is face down. Bits 2 and 3 hold the commander marker.
pub const COMP_TOKEN: u8 = 0b0001;
pub const COMP_FACE_DOWN: u8 = 0b0010;
/// `ZoneMove.b` bit: bits 8..32 hold a second destination (`pack_dest`, 24 bits). In a move to the command zone
/// it is the one the move had before, where a component that is not a commander goes (CR 903.9c); in any other
/// move it is where a replacement sends the cards of a merged token, its tokens going where the move does
/// (CR 731.3e).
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
/// `ZoneMove.b` bit: the cards of the permanent go into its owner's library and that player has yet to say
/// in what order (CR 731.3a, 713.8a; [`Tucked`]).
pub const ORDER_WAITS: u32 = 4;

/// What a player said so far of the order in which the cards of their permanent go into their library
/// (CR 731.3a), as the move holds it: the cards named, each by its place among those left, the uppermost first,
/// all in one number. It is 0 before the first and starts from 1, so that it also says how many were named: of `k`
/// cards `s` make one from `P` up to `2 P - 1`, with `P = k (k - 1) .. (k - s + 1)`, at most `2 P` for one more.
/// It stands in the move's `b` past [`ORDER_WAITS`]; where [`ORIG_DEST`] takes bits 8 to 31 of that, its low 5
/// bits stay there and the others stand in the place of `c`, which says nothing of a zone that is no library
/// ([`dest`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Tucked(u32);

/// The bits of `b` that [`Tucked`] has beside a second destination, and all of them.
const TUCKED_LOW: u32 = 5;
const TUCKED_B: u32 = 29;
// 10 cards, and beside a second destination the 9 that do not go where the move does.
const _: () = assert!(MAX_COMPONENTS == 10 && 2 * 3_628_800 < 1 << TUCKED_B);
const _: () = assert!(2 * 362_880 < 1 << (TUCKED_LOW + 16));

impl Tucked {
    /// What the move `ev` holds.
    pub const fn of(ev: &Event) -> Self {
        Self(if ev.b & ORIG_DEST == 0 {
            ev.b >> 3
        } else {
            ev.b >> 3 & 0x1F | (ev.c() >> 8) << TUCKED_LOW
        })
    }

    /// `ev` with this in it.
    #[must_use]
    pub const fn put(self, ev: Event) -> Event {
        if ev.b & ORIG_DEST == 0 {
            return ev.with_b(ev.b & 7 | self.0 << 3);
        }
        ev.with_b(ev.b & !0xF8 | (self.0 & 0x1F) << 3)
            .with_c(ev.c() & 0xFF | (self.0 >> TUCKED_LOW) << 8)
    }

    /// One more card named, the `pick`th of the `left` that are left.
    #[must_use]
    pub const fn named(self, pick: u32, left: u32) -> Self {
        Self((if self.0 == 0 { 1 } else { self.0 }) * left + pick)
    }

    /// How many of `k` cards were named.
    pub const fn step(self, k: u32) -> u32 {
        let (mut s, mut p) = (0, 1u32);
        while s + 1 < k && self.0 >= 2 * p {
            p *= k - s;
            s += 1;
        }
        s
    }

    /// Puts the cards `list` in the order named: nothing to do when none was.
    fn sort(self, list: &mut [usize]) {
        let (mut rank, k) = (self.0, list.len());
        let mut picks = [0usize; MAX_COMPONENTS];
        for i in (0..self.step(k as u32) as usize).rev() {
            let left = (k - i) as u32;
            if let Some(p) = picks.get_mut(i) {
                *p = (rank % left) as usize;
            }
            rank /= left;
        }
        for (i, &p) in picks.iter().take(k).enumerate() {
            // The card named goes before those left, which keep their order.
            if let Some(rest) = list.get_mut(i..=i + p) {
                rest.rotate_right(1);
            }
        }
    }
}

/// How many cards of the permanent with the pile `p`, moved as `ev`, go into its owner's library: all but its
/// tokens, and but a commander that its owner has go to the command zone (CR 903.9c).
pub fn cards_tucked(p: &Pile, ev: &Event, n: usize) -> u32 {
    if ev.gone().is_some() {
        return 0;
    }
    (0..usize::from(p.len))
        .filter(|&i| tucks(pile_comp(p, i), ev, n))
        .count() as u32
}

/// Whether of the permanent moved as `ev` only a commander among its parts goes into the command zone, and the
/// others where the move was going (CR 903.9c).
fn commander_apart(ev: &Event, n: usize) -> bool {
    zone::kind(zone::unpack_dest(ev.c()).0, n) == ZoneKind::Command
        && ev.b & ORIG_DEST != 0
        && !crate::mutant::on("meld-all-components-to-command")
}

/// Where the permanent that `ev` moves goes itself. Beside a second destination the place in a zone that is no
/// library is none: an order said stands there ([`Tucked`]). Only a permanent of several cards (`PILE`) has one.
#[inline]
pub(super) fn dest<const PILE: bool>(ev: &Event, n: usize) -> u32 {
    let c = ev.c();
    if !PILE || ev.b & ORIG_DEST == 0 || zone::kind(zone::unpack_dest(c).0, n) == ZoneKind::Library
    {
        return c;
    }
    c & 0xFF
}

/// The destination of the part `c` of a permanent moved as `ev` ([`ORIG_DEST`]).
pub fn dest_of(c: u32, ev: &Event, n: usize) -> u32 {
    let second = if zone::kind(zone::unpack_dest(ev.c()).0, n) == ZoneKind::Command {
        (c >> 30) & 3 == 0 && commander_apart(ev, n)
    } else {
        ev.b & ORIG_DEST != 0 && comp_flags(c) & COMP_TOKEN == 0
    };
    if second {
        ev.b >> 8
    } else {
        dest::<true>(ev, n)
    }
}

/// The zone that the commander among the parts of the permanent with the pile `p` goes to as `ev` moves it to `to`:
/// another one where a replacement sends the cards of a merged token (CR 731.3e, 903.9a).
fn commander_to(p: &Pile, ev: &Event, to: u8, n: usize) -> u8 {
    (0..usize::from(p.len))
        .map(|i| pile_comp(p, i))
        .find(|c| (c >> 30) & 3 != 0)
        .map(|c| dest_of(c, ev, n))
        .filter(|&d| d != dest::<true>(ev, n))
        .map_or(to, |d| zone::unpack_dest(d).0)
}

/// Whether the part `c` is a card that goes into the library.
fn tucks(c: u32, ev: &Event, n: usize) -> bool {
    comp_flags(c) & COMP_TOKEN == 0
        && zone::kind(zone::unpack_dest(dest_of(c, ev, n)).0, n) == ZoneKind::Library
}

/// The order in which the parts of the permanent with the pile `p`, moved as `ev`, leave: as they lie, those that
/// go into the library as their owner said (CR 731.3a), a commander before all of them if `cmd`.
fn leave_order(p: &Pile, ev: &Event, (n, cmd): (usize, bool)) -> [usize; MAX_COMPONENTS] {
    let len = usize::from(p.len);
    let mut order: [usize; MAX_COMPONENTS] = core::array::from_fn(|i| i);
    if cards_tucked(p, ev, n) > 1 {
        let goes = |i: &usize| tucks(pile_comp(p, *i), ev, n);
        let (mut tucked, mut k) = ([0usize; MAX_COMPONENTS], 0);
        for (t, i) in tucked.iter_mut().zip((0..len).filter(goes)) {
            (*t, k) = (i, k + 1);
        }
        Tucked::of(ev).sort(tucked.get_mut(..k).unwrap_or(&mut []));
        for (o, &i) in (order.iter_mut().take(len).filter(|i| goes(i))).zip(&tucked) {
            *o = i;
        }
    }
    let is_cmdr = |&i: &usize| (pile_comp(p, i) >> 30) & 3 != 0;
    if cmd && let Some(at) = order.iter().take(len).position(is_cmdr) {
        order.get_mut(..=at).unwrap_or(&mut []).rotate_right(1);
    }
    order
}

/// Whether the owner of the permanent that `ev` moves has yet to say in what order its cards go into their
/// library.
pub fn order_waits(ev: &Event, n: usize) -> bool {
    ev.kind == K::ZoneMove as u8
        && ev.b & ORDER_WAITS != 0
        && ev.gone().is_none()
        && matches!(
            zone::kind(zone::unpack_dest(ev.c()).0, n),
            ZoneKind::Library | ZoneKind::Command
        )
}
const COMP_BAD_MELD: u8 = 0b0011;
const _: () = assert!(Pile::SIZE == 48);

/// Whether some permanent is melded or merged, or a pile of one that left is still held: `free` has a
/// cleared bit. The one test a game without such a permanent pays where what the lower components have
/// is read apart (CR 702.140e).
#[inline(always)]
pub fn any(piles: &[Pile], free: &[u32]) -> bool {
    let (full, rem) = (piles.len() / 32, piles.len() % 32);
    free.get(..full)
        .is_some_and(|ws| ws.iter().any(|&w| w != u32::MAX))
        || (rem != 0 && free.get(full).is_some_and(|&w| w != (1u32 << rem) - 1))
}

/// How often the permanent `s` has mutated (CR 702.140c): the parts of its pile but the one it entered
/// as; 0 for one that is not merged.
#[inline(always)]
pub fn times_mutated(piles: &[Pile], s: &Slot) -> u32 {
    if s.pile == 0 {
        return 0;
    }
    // Engine point (CR 702.140c): wrong, the first card counts too.
    let first = u8::from(!crate::mutant::on("times-mutated-counts-the-first-card"));
    (piles.get(usize::from(s.pile) - 1))
        .filter(|p| p.flags & PILE_MERGE != 0)
        .map_or(0, |p| u32::from(p.len.saturating_sub(first)))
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
        sl.base = patch::copy_val::pack(sl.card, 0, 0);
    } else {
        sl.status &= !status::TOKEN;
        sl.base = 0;
    }
}
/// Takes out which card component `idx` of `p` is, for a seat that may not look at it (CR 708.5): the card, its
/// face and its commander marker. Whose it is, and that it lies there face down, stay.
pub fn cover_comp(p: &mut Pile, idx: usize) {
    let c = pile_comp(p, idx);
    set_comp_at(p, idx, c & 0x3F00_0000);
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
    // Engine point: wrong, it stays face down under a face-up card.
    if (comp_flags(top) & COMP_FACE_DOWN == 0 && s.status & status::FACE_DOWN != 0)
        && !crate::mutant::on("merged-over-stays-face-down")
    {
        s.status &= !status::FACE_DOWN;
        (s.down, s.known) = (0, all);
    }
}

/// The pile of the permanent `s`, the object `obj`, as the first card merges with it: its own card alone.
fn pile_of_one(s: &Slot, obj: u32) -> Pile {
    let mut p = Pile::ZERO;
    let mut fl = (s.cmdr & 3) << 2;
    if s.status & status::TOKEN != 0 {
        fl |= COMP_TOKEN;
    }
    if s.status & status::FACE_DOWN != 0 {
        fl |= COMP_FACE_DOWN;
    }
    (p.obj, p.len, p.flags, p.refs) = (obj, 1, PILE_MERGE, 1);
    p.comp_0_top = pack_comp(s.card, s.face, s.owner(), fl);
    p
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
            || usize::from(comp_owner(new)) >= self.n
            || ev.c() & 0xFC != 0;
        let cp = || cap(Capacity::Pile, 1, 0);
        let live = self.live_pile(pool, si);
        if bad || (sl.pile != 0 && live.is_none_or(|(_, p)| p.flags != PILE_MERGE)) {
            return Err(EmitError::BadOperand(K::SetFace));
        }
        let (row, mut p, fresh) = match live {
            Some((r, p)) => (r, p, false),
            None => {
                let r = first_set_from(pool.1, 0, pool.0.len()).ok_or_else(cp)?;
                (r, pile_of_one(&sl, ev.a), true)
            }
        };
        let len = usize::from(p.len);
        if len >= MAX_COMPONENTS {
            return Err(cap(Capacity::Pile, 1, 0));
        }
        let pid = u16::try_from(row + 1).map_err(|_| cp())?;
        let (top, parent, links) = self.merged_values(&sl, ev)?;
        let held = (parent, patch::copy_val::patch(sl.base));
        let copies = self.copies_fit(&sl, ev, links.as_slice().len())?;
        let rows = self.chain_save(held, links.as_slice(), (K::SetFace, b))?;
        self.save_pile(pool, (row, fresh, b))?;
        self.save_slot(si, slot_at::BASE, 4, b)?;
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
        let patch = self.chain_put(held, links.as_slice(), &rows);
        let (shown, top) = (top, pile_comp(&p, 0));
        let all = ((1u32 << self.n) - 1) as u8;
        let cmdr_any =
            (0..usize::from(p.len)).fold(0u8, |m, i| m | ((pile_comp(&p, i) >> 30) & 3) as u8);
        if let Some(s) = self.slots.get_mut(si) {
            (s.card, s.face, s.pile, s.timestamp) = (shown.0, shown.1, pid, ts);
            s.base = patch::copy_val::pack(shown.0, shown.1, patch);
            s.set_owner(comp_owner(top));
            s.cmdr = (s.cmdr & !3) | cmdr_any;
            if comp_flags(top) & COMP_TOKEN != 0 {
                s.status |= status::TOKEN;
            } else {
                s.status &= !status::TOKEN;
            }
            face_up_under(s, top, all);
        }
        if copies {
            self.merge_copies(&sl, ev)?;
        }
        let t = Touched {
            slot: Some(si as u16),
            rekeyed: copies,
            ..Default::default()
        };
        Ok((ObjRef::NONE, t))
    }
    /// The card and face on top of the permanent `sl` once `ev` merged a spell with it, and the exceptions it has:
    /// the patch that says what the top one's are, and on it the abilities of every card below (CR 731.2a,
    /// 702.140e). What the permanent was is its values then, a copy effect's too (CR 613.2a).
    fn merged_values(
        &self,
        sl: &Slot,
        ev: &Event,
    ) -> Result<((u16, u8), u8, patch::Links), EmitError> {
        use patch::copy_val;
        let was = match (ev.c() >> 16).checked_sub(1) {
            None => copy_val::pack(sl.card, sl.face, copy_val::patch(sl.base)),
            Some(row) => (self.ce.get(row as usize))
                .map(|r| copy_val::from_regs(r.regs))
                .ok_or(EmitError::BadOperand(K::SetFace))?,
        };
        self.merged_from(was, sl, ev)
    }
    /// [`Self::merged_values`] of a permanent `sl` whose values were `was`.
    fn merged_from(
        &self,
        was: u32,
        sl: &Slot,
        ev: &Event,
    ) -> Result<((u16, u8), u8, patch::Links), EmitError> {
        use patch::copy_val;
        let new = copy_val::pack(comp_card(ev.b), comp_face(ev.b), (ev.c() >> 8) as u8);
        let over = ev.c() & MERGE_OVER != 0;
        let (top, under) = if over { (new, was) } else { (was, new) };
        let mut links = patch::Links::NONE;
        // CR 708.2a: a face-down card has no abilities, under a face-up one either.
        if !over || sl.status & status::FACE_DOWN == 0 {
            links.under(self.patches, under)?;
        }
        Ok(((top as u16, (top >> 16) as u8), copy_val::patch(top), links))
    }
    /// The next record from row `from` of a copy effect on the permanent of `ev` alone, other than the one that
    /// `ev` says ends.
    fn copy_on(&self, ev: &Event, from: usize) -> Option<(usize, u32)> {
        let named = (ev.c() >> 16) as usize;
        let mut rows = self.ce.iter().enumerate().skip(from);
        rows.find(|(k, r)| {
            !zone::bit(self.ce_free, *k)
                && ce::record_layer(r) == LAYER_L1A
                && r.scope == ev.a
                && k + 1 != named
        })
        .map(|(k, r)| (k, patch::copy_val::from_regs(r.regs)))
    }
    /// Whether `ev` has the copy effects on the permanent merge too ([`Self::merge_copies`]); a stall when the patch
    /// pool has no room for that beside `used` more patches.
    fn copies_fit(&self, sl: &Slot, ev: &Event, used: usize) -> Result<bool, EmitError> {
        // Engine point (CR 613.2a): wrong, the copy effect hides the merge until it ends.
        if ev.c() & MERGE_COPIES == 0 || crate::mutant::on("merge-under-a-copy-that-ends") {
            return Ok(false);
        }
        let (mut need, mut from) = (used, 0);
        while let Some((k, was)) = self.copy_on(ev, from) {
            let (_, parent, links) = self.merged_from(was, sl, ev)?;
            let n = links.as_slice().len();
            if n + patch::chain(self.patches, parent).count() > patch::MAX_CHAIN {
                return Err(cap(Capacity::Patch, 1, 0));
            }
            (need, from) = (need + n, k + 1);
        }
        let free = (0..self.patches.len())
            .filter(|&i| zone::bit(self.patches_free, i))
            .count();
        if need > free {
            return Err(cap(Capacity::Patch, need as u32, free as u32));
        }
        Ok(true)
    }
    /// The card that `ev` merges with the permanent `sl` is over or under what each copy effect on it alone makes
    /// it, too: as the effect ends the permanent is what its own cards make it (CR 613.2a, 731.2a).
    #[cold]
    fn merge_copies(&mut self, sl: &Slot, ev: &Event) -> Result<(), EmitError> {
        use patch::copy_val;
        let (at, mut from) = ((K::SetFace, ev.batch), 0);
        while let Some((k, was)) = self.copy_on(ev, from) {
            let (top, parent, links) = self.merged_from(was, sl, ev)?;
            let held = (parent, copy_val::patch(was));
            let rows = self.chain_save(held, links.as_slice(), at)?;
            self.save_ce(k, ev.batch)?;
            let id = self.chain_put(held, links.as_slice(), &rows);
            if let Some(r) = self.ce.get_mut(k) {
                let [card, face, _] = copy_val::to_regs(copy_val::pack(top.0, top.1, id));
                (r.regs[0], r.regs[1]) = (card, face);
            }
            from = k + 1;
        }
        Ok(())
    }
    /// The merged permanent in slot `si` has the abilities of the faces that its lower cards `turned` show now
    /// (`(card, was, is)`; CR 702.140e, 731.2i). One that is a copy of another card is not found, and shows what
    /// it copies as before.
    fn turn_lower(
        &mut self,
        si: usize,
        turned: &mut [Option<(u16, u8, u8)>],
        at: (K, u16),
    ) -> Result<(), EmitError> {
        let base = self.slots.get(si).map_or(0, |s| s.base);
        let old = patch::copy_val::patch(base);
        self.save_slot(si, slot_at::BASE, 4, at.1)?;
        let (keep, links) = patch::Links::turned(self.patches, old, turned)?;
        if links.as_slice().is_empty() {
            return Ok(());
        }
        let rows = self.chain_save((keep, old), links.as_slice(), at)?;
        let id = self.chain_put((keep, old), links.as_slice(), &rows);
        if let Some(s) = self.slots.get_mut(si) {
            s.base = base & 0x00FF_FFFF | u32::from(id) << 24;
        }
        Ok(())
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
    /// The slot of the one card that a set gathers of the permanent that `ev` moves, whose cards are to have the
    /// slots `words` ([`Self::pile_swept`]): the first that goes where the move was going, and not a commander that is
    /// put into the command zone (CR 713.8e, 731.3, 903.9c). `None` when the set gathers all of them, and for one card.
    fn gathers_one(&self, pool: &PilePool<'_>, ev: &Event, words: &SweptBuf) -> Option<usize> {
        let (t, _) = self.set_tail()?;
        let asked = *self.frames.get(t + sets::tail::CAPTURE)? & sets::tail::CAPTURE_ONE != 0;
        // Engine point (CR 713.8e, 731.3): wrong, each card of a permanent is an object that moved.
        if !asked || crate::mutant::on("set-gathers-each-merged-card") {
            return None;
        }
        let si = usize::from(crate::store::resolve(self.slots, ObjRef::from_u32(ev.a))?);
        let (_, p) = self.live_pile(pool, si)?;
        // Engine point (CR 903.9c): wrong, it is the first to leave, the commander among them.
        let apart =
            commander_apart(ev, self.n) && !crate::mutant::on("gathered-card-is-the-commander");
        let order = leave_order(&p, ev, (self.n, commander_apart(ev, self.n)));
        let goes = |&i: &usize| !apart || (pile_comp(&p, i) >> 30) & 3 == 0;
        let k = order.iter().take(usize::from(p.len)).position(goes);
        words.get(1 + k.unwrap_or(0)).map(|&s| usize::from(s))
    }
    /// The zone whose pending-return bit the move `ev` of slot `si` to `to` leaves ([`commander_to`]).
    #[inline(always)]
    pub(super) fn commander_zone<const PILE: bool>(
        &self,
        ctx: Option<&PileCtx<'_, '_>>,
        (si, to, ev): (usize, u8, &Event),
    ) -> u8 {
        let live = ctx.filter(|_| PILE).and_then(|c| self.live_pile(&c.0, si));
        live.map_or(to, |(_, p)| commander_to(&p, ev, to, self.n))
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
        let to = zone::unpack_dest(ev.c()).0;
        let (bad, b) = (EmitError::BadOperand(K::ZoneMove), ev.batch);
        let (row, pile) = self.live_pile(pool, si).ok_or(bad)?;
        self.save_pile(pool, (row, pile.refs <= 1, b))?;
        let cmd = commander_apart(ev, self.n);
        let len = usize::from(pile.len);
        let order = leave_order(&pile, ev, (self.n, cmd));
        let at_ord = |k: usize| pile_comp(&pile, order.get(k).copied().unwrap_or(0));
        let mut l = PileLeave(row, at_ord(0), 0, [Default::default(); MAX_EXTRA]);
        if to == zone::NONE {
            return Ok(l);
        }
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
            let (dest, pos) = zone::unpack_dest(dest_of(comp, ev, self.n));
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
pub(super) fn is_pile_leave(slots: &[Slot], n: usize, ev: &Event) -> bool {
    let si = ObjRef::from_u32(ev.a).slot as usize;
    ev.cause != Cause::Create as u8
        && slots
            .get(si)
            .is_some_and(|s| s.pile != 0 && s.zone != zone::stack(n))
}
/// Whether `ev` turns a merged permanent over, face up or face down, so that its parts turn too
/// ([`fold_turn_parts`]).
pub(super) fn turns_parts<G: EmitStore + ?Sized>(g: &mut G, kind: K, ev: &Event) -> bool {
    use faces::face_change::{CONVERT, FLIP, TRANSFORM};
    (matches!(kind, K::TurnFaceUp | K::TurnFaceDown)
        || kind == K::SetFace && matches!(ev.cause, TRANSFORM | CONVERT | FLIP))
        && (g.regions().slots)
            .get(usize::from(ObjRef::from_u32(ev.a).slot))
            .is_some_and(|s| s.pile != 0)
}

/// Turns a merged permanent and its parts: a transform, convert or flip each part `ev.b` names, one bit a
/// part from the top (CR 731.2h, 731.2i; `c` stays the face the top shows after); turning it face down
/// or face up all of them (CR 731.2f), a double-faced part with its front face up (CR 712.12a).
#[cold]
#[inline(never)]
pub(super) fn fold_turn_parts<G: EmitStore + ?Sized>(
    g: &mut G,
    kind: K,
    ev: &Event,
    p: &[u16],
) -> FoldRes {
    let (mut r, pool) = g.regions_piles();
    let si = r.live(ev.a)?;
    if let Some((row, mut pile)) =
        (r.live_pile(&pool, si)).filter(|(_, p)| p.flags & PILE_MERGE != 0)
        // Engine point (CR 731.2f, 731.2i): wrong, only the top part turns.
        && !crate::mutant::on("only-the-top-part-turns")
    {
        r.save_pile(&pool, (row, false, ev.batch))?;
        let mut turned = [None; MAX_COMPONENTS];
        let flipped = (r.slots.get(si)).is_some_and(|s| s.status & status::FLIPPED != 0);
        for i in 0..usize::from(pile.len).min(MAX_COMPONENTS) {
            let c = pile_comp(&pile, i);
            let (card, own, fl) = (comp_card(c), comp_owner(c), comp_flags(c));
            let (face, fl) = match kind {
                K::TurnFaceDown => (comp_face(c), fl | COMP_FACE_DOWN),
                K::TurnFaceUp if fl & COMP_TOKEN != 0 || flipped => {
                    (comp_face(c), fl & !COMP_FACE_DOWN)
                }
                K::TurnFaceUp => (0, fl & !COMP_FACE_DOWN),
                _ => (comp_face(c) ^ (ev.b >> i & 1) as u8, fl),
            };
            set_comp_at(&mut pile, i, pack_comp(card, face, own, fl));
            if let Some(t) = turned.get_mut(i).filter(|_| i > 0 && face != comp_face(c)) {
                *t = Some((card, comp_face(c), face));
            }
        }
        r.turn_lower(si, &mut turned, (kind, ev.batch))?;
        if let Some(w) = pool.0.get_mut(row) {
            *w = pile;
        }
    }
    let t = g.regions().fold(kind, ev, p)?;
    // What the permanent shows is among its values.
    if let Some(s) = g.regions().slots.get_mut(si) {
        s.base = patch::copy_val::pack(s.card, s.face, patch::copy_val::patch(s.base));
    }
    Ok(t)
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
/// The move `ev` as a set sweeps the slots of what it does not gather ([`NO_COLLECT`]).
fn uncollected(ev: &Event) -> Event {
    ev.with_cause(Cause::Destroy as u8)
        .with_flags(ev.flags() | moves::NO_COLLECT)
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
    // Of a permanent that a set gathers one card of, the others are swept as cards that it does not gather.
    let one = r.gathers_one(&pool, ev, &words).filter(|_| active);
    let rest = one.map_or(*ev, |_| uncollected(ev));
    if active {
        r.sweep_save(sw, &rest, &words)?;
    }
    if let Some(si) = one {
        r.sweep_save(sets::Swept::One(si), ev, &words)?;
    }
    let mut ctx = (pool, ([0; MAX_EXTRA], 0));
    let (obj, mut t) = r.fold_zone_move::<true>(ev, Some(&mut ctx))?;
    if active {
        t.swept = r.sweep_put(sw, &rest, &words);
    }
    if let Some(si) = one {
        t.swept |= r.sweep_put(sets::Swept::One(si), ev, &words);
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
