//! Meld event emission and pile creation/departure (CR 701.42a, 713.5c, 713.8).

gx_alloc::install!();

use gx_state::event::emit::pile::{PILE_MELD, REVERSE_ORDER, pack_comp};
use gx_state::event::emit::{
    NO_BODY, RESOLVE_KIND, RESOLVE_OBJ, face_change, frame_bytes, frame_set, set_tail,
};
use gx_state::event::verify::StoreFacets;
use gx_state::event::{
    EmitError, Event, EventKind as K, WRITES, emit, emit_batch, open_mark, rollback,
};
use gx_state::journal::{Capacity, MarkHandle, Undo};
use gx_state::store::{ObjRef, d04_control_stack::FrameResolve, d11_copy_faces::Pile, n4};
use gx_state::zone::{self, Cause, Pos, bit, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;
const N: usize = n4::N;

struct H(Box<St>, Box<Dv>);

impl H {
    fn new() -> Self {
        let mut g = Box::new(St::EMPTY);
        g.header.seat_fields[0] = 2;
        Self(g, Box::new(Dv::ZERO))
    }
    fn melded() -> (Self, ObjRef) {
        let mut h = Self::new();
        let a = h.mv(0, 0, zone::battlefield(N), Cause::Create, 10);
        h.em(meld(a));
        (h, a)
    }
    fn em_res(&mut self, e: &Event) -> Result<ObjRef, EmitError> {
        emit::<Undo, (), St>(&mut self.0, &mut self.1, &mut (), e, &[])
    }
    fn em(&mut self, e: Event) -> ObjRef {
        let (before, armed) = (*self.0, gx_alloc::check::arm());
        let r = self.em_res(&e).unwrap();
        assert_eq!(armed.disarm(), 0, "emit allocated");
        assert_eq!(before.touched(&self.0) & !WRITES[e.kind as usize], 0);
        r
    }
    fn mv(&mut self, b: u16, a: u32, z: u8, c: Cause, arg: u32) -> ObjRef {
        let p = if c == Cause::Create {
            Pos::Bottom
        } else {
            Pos::Top
        };
        self.em(Event::zone_move(b, a, pack_dest(z, p), c).with_b(arg))
    }
    fn mark(&mut self) -> (Box<St>, MarkHandle) {
        let snap = self.0.clone();
        (snap, open_mark::<Undo, (), St>(&mut self.0, &()).unwrap())
    }
    fn rb(&mut self, snap: &St, m: MarkHandle) {
        rollback::<Undo, (), St>(&mut self.0, &mut self.1, &mut (), m, &mut [], &[]).unwrap();
        assert!(*self.0 == *snap);
    }
    fn seg(&self, z: u8) -> &[u16] {
        zone::segment(&self.0.order, &self.0.zones, &n4::ZONE_HEADER_IDX, z)
    }
}

fn meld(a: ObjRef) -> Event {
    let e = Event::new(K::SetFace, 1).with_a(a.to_u32()).with_c(12);
    e.with_b(pack_comp(11, 0, 0, 0))
        .with_cause(face_change::MELD)
}

#[test]
fn set_face_meld_creates_pile_and_departs_to_two_cards() {
    let (mut h, a) = H::melded();
    let (s, p) = (h.0.slots[a.slot as usize], h.0.piles[0]);
    assert!((s.card, s.face, s.pile, bit(&h.0.piles_free, 0)) == (12, 0, 1, false));
    assert!((p.obj, p.len, p.flags, p.refs) == (a.to_u32(), 2, PILE_MELD, 1));
    assert_eq!((p.comp_0_top as u16, p.comp_1 as u16), (10, 11));

    let (gy, ex) = (zone::graveyard(0), zone::exile(N));
    let (snap, m) = h.mark();
    h.mv(2, a.to_u32(), gy, Cause::Destroy, 0);
    let zs = h.seg(gy);
    let (s0, s1) = (h.0.slots[zs[0] as usize], h.0.slots[zs[1] as usize]);
    assert!(bit(&h.0.piles_free, 0) && h.0.piles[0] == Pile::ZERO);
    assert!((zs.len(), s0.card, s1.card, s0.pile, s1.pile) == (2, 10, 11, 0, 0));
    h.rb(&snap, m);
    let (snap, m) = h.mark();
    h.mv(2, a.to_u32(), ex, Cause::Exile, REVERSE_ORDER);
    let zs = h.seg(ex);
    let (s0, s1) = (h.0.slots[zs[0] as usize], h.0.slots[zs[1] as usize]);
    assert!((s0.card, s1.card) == (11, 10) && s0.timestamp < s1.timestamp);
    h.rb(&snap, m);
    h.mv(2, a.to_u32(), zone::NONE, Cause::Cease, 0);
    assert!(bit(&h.0.piles_free, 0) && h.0.piles[0] == Pile::ZERO && zone::used(&h.0.zones) == 0);
}

#[test]
fn meld_collect_batch_validation_rollback_and_capacity() {
    let (mut h, a) = H::melded();
    let (t, ex, bf) = (FrameResolve::SIZE, zone::exile(N), zone::battlefield(N));
    let sz = t + 8 + h.0.slots.len() / 8;
    let push = Event::new(K::FramePush, 2).with_a(NO_BODY);
    h.em(push.with_c(frame_bytes(RESOLVE_KIND, sz, 0)));
    let f = [(RESOLVE_OBJ, 4, a.to_u32()), (t + set_tail::K, 1, 1)];
    let f2 = [(t + set_tail::COLLECT, 1, 0), (t + set_tail::BATCH, 4, 7)];
    for (o, w, v) in f.into_iter().chain(f2) {
        let ev = Event::new(K::FrameSet, 2).with_b(v);
        h.em(ev.with_c(frame_set(o as u16, w)));
    }
    let (snap, m) = h.mark();
    h.mv(7, a.to_u32(), ex, Cause::Exile, 0);
    for &si in h.seg(ex) {
        assert_ne!(
            h.0.frames[t + set_tail::SETS + usize::from(si) / 8] & (1 << (si % 8)),
            0
        );
    }
    h.rb(&snap, m);
    let mut h2 = H::new();
    let x = h2.mv(0, 0, ex, Cause::Create, 10);
    let y = h2.mv(0, 1, ex, Cause::Create, 11);
    assert_eq!(h2.em_res(&meld(x)), Err(EmitError::BadOperand(K::SetFace)));
    let (snap, m) = h2.mark();
    let mut nx = x;
    nx.incarnation = zone::next_incarnation(x.incarnation);
    let e0 = Event::zone_move(0, x.to_u32(), pack_dest(bf, Pos::Bottom), Cause::Meld);
    let e2 = Event::zone_move(0, y.to_u32(), pack_dest(zone::NONE, Pos::Top), Cause::Cease);
    let (mut rows, mut out) = ([e0, meld(nx), e2], [ObjRef::NONE; 3]);
    emit_batch::<Undo, (), St>(&mut h2.0, &mut h2.1, &mut (), &mut rows, &[], &mut out).unwrap();
    let s = h2.0.slots[x.slot as usize];
    assert_eq!((out[0], s.card, s.pile), (nx, 12, 1));
    h2.rb(&snap, m);
    h2.0.piles_free.fill(0);
    let c = h2.mv(0, 2, bf, Cause::Create, 10);
    let snap2 = h2.0.clone();
    assert!(matches!(h2.em_res(&meld(c)), Err(EmitError::Capacity(k)) if k.what == Capacity::Pile));
    assert!(*h2.0 == *snap2);
}
