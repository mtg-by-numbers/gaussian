//! CR 400.7 per-viewer opaque handles (`ViewerHandles`, `SeatView::handle`):
//! stable across turns/list shifts, per-viewer keyed, rotated on `ZoneMove` and
//! `on_shuffle`, zero allocation, and invariant under `kit::permute`.

gx_alloc::install!();

use gx_encode::kit::{permute, restore};
use gx_encode::view::{Board, Place, SeatView, ViewerHandles};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::store::n4::{Derived, N, Store};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};

struct World(Box<Store>, Box<Derived>);

impl World {
    fn new() -> Self {
        Self(Box::new(Store::EMPTY), Box::new(Derived::ZERO))
    }
    fn em(&mut self, ev: Event) {
        emit::<NoJournal, (), Store>(&mut self.0, &mut self.1, &mut (), &ev, &[]).unwrap();
    }
    fn create(&mut self, slot: u32, z: u8, owner: u8, card: u16) {
        let ev = Event::zone_move(0, slot, pack_dest(z, Pos::Bottom), Cause::Create)
            .with_b(u32::from(card) | u32::from(owner) << 24);
        self.em(ev);
    }
    fn move_to(&mut self, slot: u16, z: u8, cause: Cause) {
        let obj = self.0.obj(slot).unwrap().to_u32();
        self.em(Event::zone_move(0, obj, pack_dest(z, Pos::Top), cause));
    }
    fn handle_of(&mut self, seat: u8, h: &ViewerHandles, place: Place, card: u16) -> u64 {
        let v = SeatView::new(Board::new(&mut *self.0, None), seat);
        let at = v.objects().find(|o| o.place == place && o.card == card).unwrap().at;
        v.handle(h, at).unwrap()
    }
}

#[test]
fn stability_per_viewer_zone_move_and_shuffle() {
    let mut w = World::new();
    w.create(5, zone::battlefield(N), 0, 101);
    w.create(6, zone::battlefield(N), 0, 102);
    w.create(8, zone::hand(0), 0, 202);
    let (mut h0, h1, h0_other) = (
        ViewerHandles::new(0xdead_beef_0001, 0),
        ViewerHandles::new(0xdead_beef_0001, 1),
        ViewerHandles::new(0xdead_beef_0002, 0),
    );
    let v0 = SeatView::new(Board::new(&mut *w.0, None), 0);
    assert_eq!(v0.handle(&h0, v0.object_count() as u16), None);
    let orig0 = v0.handle(&h0, 1).unwrap();
    assert!(orig0 != 0 && orig0 != v0.handle(&h0_other, 1).unwrap());
    assert_ne!(orig0, w.handle_of(1, &h1, Place::Battlefield, 102));

    w.0.turn_plan.turn_no += 1;
    w.0.slots[6].status |= status::TAPPED;
    w.move_to(5, zone::graveyard(0), Cause::Destroy);
    let v0 = SeatView::new(Board::new(&mut *w.0, None), 0);
    let at = v0.objects().find(|o| o.place == Place::Battlefield).unwrap().at;
    assert_eq!((at, v0.handle(&h0, at)), (0, Some(orig0)));

    let hand_orig = w.handle_of(0, &h0, Place::Hand, 202);
    w.move_to(6, zone::hand(0), Cause::Effect);
    let bounced = w.handle_of(0, &h0, Place::Hand, 102);
    w.move_to(6, zone::battlefield(N), Cause::Resolve);
    let returned = w.handle_of(0, &h0, Place::Battlefield, 102);
    w.move_to(6, zone::exile(N), Cause::Exile);
    let exiled = w.handle_of(0, &h0, Place::Exile, 102);
    assert!(bounced != orig0 && returned != orig0 && returned != bounced && exiled != returned);

    h0.on_shuffle(0);
    assert_eq!(h0.shuffle_epoch(0), 1);
    assert_ne!(w.handle_of(0, &h0, Place::Hand, 202), hand_orig);
    assert_eq!(w.handle_of(0, &h0, Place::Exile, 102), exiled);
}

#[test]
fn zero_alloc_and_no_hidden_identity_leak() {
    let build = |face_down_card: u16| {
        let mut w = World::new();
        w.create(0, zone::battlefield(N), 1, face_down_card);
        let obj0 = w.0.obj(0).unwrap().to_u32();
        w.em(Event::new(K::TurnFaceDown, 0).with_a(obj0));
        w.create(1, zone::exile(N), 1, 302);
        w.0.slots[1].status |= status::FACE_DOWN;
        w.0.slots[1].known = 1 << 1;
        for (i, c) in [(2, 303), (3, 304), (4, 305), (5, 306)] {
            w.create(i, zone::library(1), 1, c);
        }
        w.create(6, zone::hand(1), 1, 307);
        w.create(7, zone::hand(0), 0, 308);
        w
    };
    let h0 = ViewerHandles::new(0x1234_5678, 0);
    let (mut a, mut b) = (build(301), build(999));
    let snap = |w: &mut World| -> Vec<u64> {
        let v = SeatView::new(Board::new(&mut *w.0, None), 0);
        let (k, mut out) = (v.object_count().min(16), [0u64; 16]);
        let armed = gx_alloc::check::arm();
        for (i, dst) in out.iter_mut().take(k).enumerate() {
            *dst = v.handle(&h0, i as u16).unwrap();
        }
        assert_eq!(armed.disarm(), 0, "SeatView::handle must not allocate");
        out[..k].to_vec()
    };
    let before = snap(&mut a);
    assert_eq!(before, snap(&mut b), "face-down identity must not leak");
    assert!(before.iter().all(|&h| h != 0));
    let mut listed_moved = 0u32;
    for seed in 1..=8u64 {
        let u = permute(&mut *a.0, 0, seed * 0x9e37_79b9);
        listed_moved += u.listed_moved;
        let after = snap(&mut a);
        restore(&mut *a.0, &u);
        assert_eq!(after, before, "kit::permute must not alter handles");
    }
    assert!(listed_moved > 0, "negative control: listed face-down cards moved");
}
