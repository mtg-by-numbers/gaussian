//! Meld event emission and pile creation/departure (CR 701.42a, 713.5c, 713.8).
gx_alloc::install!();
use gx_state::event::emit::pile::{COMP_TOKEN, MAX_COMPONENTS, MERGE_OVER, ORDER_WAITS, PILE_MELD, PILE_MERGE, Tucked, pack_comp, pile_comp, with_orig_dest};
use gx_state::event::emit::{NO_BODY, RESOLVE_KIND, RESOLVE_OBJ, face_change, frame_bytes, frame_set, set_tail};
use gx_state::event::verify::StoreFacets;
use gx_state::event::{EmitError, Event, EventKind as K, WRITES, emit, emit_batch, open_mark, rollback};
use gx_state::journal::{Capacity, MarkHandle, Undo};
use gx_state::store::{ObjRef, d04_control_stack::FrameResolve, d11_copy_faces::Pile, n4};
use gx_state::zone::{self, Cause, Pos, bit, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;
struct H(Box<St>, Box<Dv>);
impl H {
    fn new() -> Self {
        let mut g = Box::new(St::EMPTY);
        g.header.seat_fields[0] = 2;
        Self(g, Box::new(Dv::ZERO))
    }
    fn em_res(&mut self, e: &Event) -> Result<ObjRef, EmitError> { emit::<Undo, (), St>(&mut self.0, &mut self.1, &mut (), e, &[]) }
    fn em(&mut self, e: Event) -> ObjRef {
        let (before, armed) = (*self.0, gx_alloc::check::arm());
        let r = self.em_res(&e).unwrap();
        assert_eq!((armed.disarm(), before.touched(&self.0) & !WRITES[e.kind as usize]), (0, 0));
        r
    }
    fn mv(&mut self, b: u16, a: u32, z: u8, c: Cause, arg: u32) -> ObjRef {
        let p = if c == Cause::Create { Pos::Bottom } else { Pos::Top };
        self.em(Event::zone_move(b, a, pack_dest(z, p), c).with_b(arg))
    }
    fn mark(&mut self) -> (Box<St>, MarkHandle) { (self.0.clone(), open_mark::<Undo, (), St>(&mut self.0, &()).unwrap()) }
    fn rb(&mut self, snap: &St, m: MarkHandle) {
        rollback::<Undo, (), St>(&mut self.0, &mut self.1, &mut (), m, &mut [], &[]).unwrap();
        assert!(*self.0 == *snap);
    }
    fn seg(&self, z: u8) -> &[u16] { zone::segment(&self.0.order, &self.0.zones, &n4::ZONE_HEADER_IDX, z) }
}
fn meld(a: ObjRef) -> Event {
    Event::new(K::SetFace, 1).with_a(a.to_u32()).with_c(12).with_b(pack_comp(11, 0, 0, 0)).with_cause(face_change::MELD)
}
#[test]
fn set_face_meld_and_pile_departure() {
    let (mut h, bf, gy, ex) = (H::new(), zone::battlefield(n4::N), zone::graveyard(0), zone::exile(n4::N));
    let a = h.mv(0, 0, bf, Cause::Create, 10);
    h.em(meld(a));
    let (s, p) = (h.0.slots[a.slot as usize], h.0.piles[0]);
    assert!((s.card, s.face, s.pile, bit(&h.0.piles_free, 0)) == (12, 0, 1, false));
    assert!((p.obj, p.len, p.flags, p.refs, p.comp_0_top as u16, p.comp_1 as u16) == (a.to_u32(), 2, PILE_MELD, 1, 10, 11));
    let (snap, m) = h.mark();
    h.mv(2, a.to_u32(), gy, Cause::Destroy, 0);
    let zs = h.seg(gy);
    let (s0, s1) = (h.0.slots[zs[0] as usize], h.0.slots[zs[1] as usize]);
    assert!(bit(&h.0.piles_free, 0) && h.0.piles[0] == Pile::ZERO && (zs.len(), s0.card, s1.card, s0.pile, s1.pile) == (2, 10, 11, 0, 0));
    h.rb(&snap, m);
    let (snap, m) = h.mark();
    let said = Tucked::default().named(1, 2).put(Event::ZERO);
    h.mv(2, a.to_u32(), zone::library(0), Cause::Effect, said.b);
    let zs = h.seg(zone::library(0));
    let (s0, s1) = (h.0.slots[zs[0] as usize], h.0.slots[zs[1] as usize]);
    assert_eq!((s0.card, s1.card), (11, 10));
    h.rb(&snap, m);
    let t = FrameResolve::SIZE;
    h.em(Event::new(K::FramePush, 2).with_a(NO_BODY).with_c(frame_bytes(RESOLVE_KIND, t + set_tail::SETS + h.0.slots.len() / 8, 0)));
    for (o, w, v) in [(RESOLVE_OBJ, 4, a.to_u32()), (t + set_tail::K, 1, 1), (t + set_tail::COLLECT, 1, 0), (t + set_tail::BATCH, 4, 7)] {
        h.em(Event::new(K::FrameSet, 2).with_b(v).with_c(frame_set(o as u16, w)));
    }
    let (snap, m) = h.mark();
    h.mv(7, a.to_u32(), ex, Cause::Exile, 0);
    for &si in h.seg(ex) { assert_ne!(h.0.frames[t + set_tail::SETS + usize::from(si) / 8] & (1 << (si % 8)), 0); }
    h.rb(&snap, m);
    h.mv(2, a.to_u32(), zone::NONE, Cause::Cease, 0);
    assert!(bit(&h.0.piles_free, 0) && h.0.piles[0] == Pile::ZERO && zone::used(&h.0.zones) == 0);
    let mut h2 = H::new();
    let (x, y) = (h2.mv(0, 0, ex, Cause::Create, 10), h2.mv(0, 1, ex, Cause::Create, 11));
    assert_eq!(h2.em_res(&meld(x)), Err(EmitError::BadOperand(K::SetFace)));
    let (snap, m) = h2.mark();
    let mut nx = x;
    nx.incarnation = zone::next_incarnation(x.incarnation);
    let mut rows = [Event::zone_move(0, x.to_u32(), pack_dest(bf, Pos::Bottom), Cause::Meld), meld(nx), Event::zone_move(0, y.to_u32(), pack_dest(zone::NONE, Pos::Top), Cause::Cease)];
    let mut out = [ObjRef::NONE; 3];
    emit_batch::<Undo, (), St>(&mut h2.0, &mut h2.1, &mut (), &mut rows, &[], &mut out).unwrap();
    assert_eq!((out[0], h2.0.slots[x.slot as usize].card, h2.0.slots[x.slot as usize].pile), (nx, 12, 1));
    h2.rb(&snap, m);
    h2.0.piles_free.fill(0);
    let (c, snap2) = (h2.mv(0, 2, bf, Cause::Create, 10), h2.0.clone());
    assert!(matches!(h2.em_res(&meld(c)), Err(EmitError::Capacity(k)) if k.what == Capacity::Pile) && *h2.0 == *snap2);
}

fn merge(a: ObjRef, card: u16, flags: u8, over: bool) -> Event {
    let c = if over { MERGE_OVER } else { 0 };
    Event::new(K::SetFace, 1).with_a(a.to_u32()).with_c(c).with_b(pack_comp(card, 0, 0, flags)).with_cause(face_change::MERGE)
}
#[test]
fn set_face_merge_over_under_and_departure() {
    let (mut h, bf, gy) = (H::new(), zone::battlefield(n4::N), zone::graveyard(0));
    let a = h.mv(0, 0, bf, Cause::Create, 10);
    let ts0 = h.0.slots[a.slot as usize].timestamp;
    let (snap, m) = h.mark();
    h.em(merge(a, 11, 0, true));
    let (s, p) = (h.0.slots[a.slot as usize], h.0.piles[0]);
    assert!((s.card, s.pile, bit(&h.0.piles_free, 0), s.zone) == (11, 1, false, bf));
    assert!(s.timestamp > ts0 && s.incarnation == a.incarnation);
    assert!((p.obj, p.len, p.flags, p.refs) == (a.to_u32(), 2, PILE_MERGE, 1));
    assert!((p.comp_0_top as u16, p.comp_1 as u16) == (11, 10));
    h.rb(&snap, m);
    assert!(h.0.slots[a.slot as usize].pile == 0 && bit(&h.0.piles_free, 0));
    // Under: the permanent keeps showing its own card; a second merge grows the pile.
    h.em(merge(a, 11, 0, false));
    assert_eq!(h.0.slots[a.slot as usize].card, 10);
    h.em(merge(a, 12, 0, true));
    let p = h.0.piles[0];
    assert!((p.len, p.comp_0_top as u16, p.comp_1 as u16, p.comp_2 as u16) == (3, 12, 10, 11));
    assert_eq!(h.0.slots[a.slot as usize].card, 12);
    // The pile leaves: every card reaches its owner's graveyard.
    h.mv(2, a.to_u32(), gy, Cause::Destroy, 0);
    let mut cards: Vec<u16> = h.seg(gy).iter().map(|&i| h.0.slots[i as usize].card).collect();
    cards.sort();
    assert!(cards == [10, 11, 12] && bit(&h.0.piles_free, 0) && h.0.piles[0] == Pile::ZERO);
}
#[test]
fn set_face_merge_token_top_and_limits() {
    let (mut h, bf) = (H::new(), zone::battlefield(n4::N));
    let a = h.mv(0, 0, bf, Cause::Create, 10);
    h.em(merge(a, 11, COMP_TOKEN, true));
    assert!(h.0.slots[a.slot as usize].status & zone::status::TOKEN != 0);
    h.em(merge(a, 12, 0, true));
    assert!(h.0.slots[a.slot as usize].status & zone::status::TOKEN == 0);
    // A meld pile and a card off the battlefield refuse; a pile of ten stalls.
    let ex = zone::exile(n4::N);
    let x = h.mv(0, 1, ex, Cause::Create, 20);
    assert_eq!(h.em_res(&merge(x, 21, 0, true)), Err(EmitError::BadOperand(K::SetFace)));
    for i in 3..MAX_COMPONENTS as u16 {
        h.em(merge(a, 30 + i, 0, false));
    }
    let snap = h.0.clone();
    assert!(matches!(h.em_res(&merge(a, 99, 0, false)), Err(EmitError::Capacity(k)) if k.what == Capacity::Pile) && *h.0 == *snap);
    assert_eq!(pile_comp(&h.0.piles[0], 0) as u16, 12);
}

/// An order said of up to ten cards is read back from the move, also beside a second destination (CR 731.3a, 903.9c).
#[test]
fn an_order_of_many_cards_stands_in_the_move() {
    let plain = Event::new(K::ZoneMove, 0).with_c(zone::pack_dest(zone::library(0), zone::Pos::Bottom));
    let home = Event::new(K::ZoneMove, 0).with_c(u32::from(zone::command(n4::N)));
    let home = home.with_b(with_orig_dest(ORDER_WAITS, plain.c()));
    for (ev, most) in [(plain, 10u32), (home, 9)] {
        for (k, first) in (2..=most).flat_map(|k| [(k, false), (k, true)]) {
            let mut e = Tucked::default().put(ev);
            for step in 0..k - 1 {
                assert_eq!(Tucked::of(&e).step(k), step);
                let left = k - step;
                let said = Tucked::of(&e).named(if first { 0 } else { left - 1 }, left);
                e = said.put(e);
                assert_eq!(Tucked::of(&e), said);
            }
            assert_eq!(Tucked::of(&e).step(k), k - 1);
            assert_eq!((e.b & 7, e.c() & 0xFF), (ev.b & 7, ev.c() & 0xFF));
        }
    }
    assert_eq!(home.b >> 8, plain.c());
}
