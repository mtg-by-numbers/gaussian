//! Turning a permanent face up or face down gives it a new timestamp (CR
//! 613.7f), and turning a flipped flip card face up keeps its flipped face
//! (CR 110.5, 710.1a): REVIEW-main-f7b03ba F9. Every emit is armed and
//! checked against its kind's write-set (03 verify); rollback restores the
//! stamps byte for byte (D6).

gx_alloc::install!();

use gx_state::event::verify::StoreFacets;
use gx_state::event::{Event, EventKind as K, WRITES, emit, open_mark, rollback};
use gx_state::journal::Undo;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};

type St = n4::Store;
type Dv = n4::Derived;

/// Emits `e` armed and checks it wrote only its kind's write-set.
fn em(g: &mut St, d: &mut Dv, e: Event) -> ObjRef {
    let before = *g;
    let armed = gx_alloc::check::arm();
    let r = emit::<Undo, (), St>(g, d, &mut (), &e, &[]).unwrap();
    assert_eq!(armed.disarm(), 0, "emit allocated");
    let t = before.touched(g);
    assert_eq!(
        t & !WRITES[e.kind as usize],
        0,
        "kind {} wrote {t:#x}",
        e.kind
    );
    r
}

fn game() -> (Box<St>, Box<Dv>, ObjRef) {
    let mut g = Box::new(St::EMPTY);
    g.header.seat_fields[0] = 2;
    let mut d = Box::new(Dv::ZERO);
    let e = Event::zone_move(
        0,
        0,
        pack_dest(zone::battlefield(4), Pos::Bottom),
        Cause::Create,
    )
    .with_b(8);
    let a = em(&mut g, &mut d, e);
    (g, d, a)
}

fn down(a: ObjRef) -> Event {
    Event::new(K::TurnFaceDown, 0).with_a(a.to_u32())
}

fn up(a: ObjRef) -> Event {
    Event::new(K::TurnFaceUp, 0).with_a(a.to_u32())
}

/// CR 613.7f: each turn gives the permanent the next timestamp and
/// advances the header's; the object stays the same (708.8).
#[test]
fn turning_face_down_and_up_stamps_the_permanent() {
    let (mut g, mut d, a) = game();
    let si = a.slot as usize;
    let t0 = g.slots[si].timestamp;
    em(&mut g, &mut d, down(a));
    let t1 = g.slots[si].timestamp;
    assert!(t1 > t0, "face down: new timestamp ({t0} to {t1})");
    assert_eq!(g.header.next_ts, t1 + 1);
    em(&mut g, &mut d, up(a));
    let t2 = g.slots[si].timestamp;
    assert!(t2 > t1, "face up: new timestamp ({t1} to {t2})");
    assert_eq!(g.header.next_ts, t2 + 1);
    assert!(g.resolve(a).is_some(), "the same object");
}

/// A permanent already face up is left as it is: no new timestamp.
#[test]
fn turning_a_face_up_permanent_up_stamps_nothing() {
    let (mut g, mut d, a) = game();
    let (ts, next) = (g.slots[a.slot as usize].timestamp, g.header.next_ts);
    em(&mut g, &mut d, up(a));
    assert_eq!(g.slots[a.slot as usize].timestamp, ts);
    assert_eq!(g.header.next_ts, next);
}

/// CR 110.5, 710.1a: flipped is a status of its own; a flipped flip card
/// turned face down and then face up shows its flipped face again.
#[test]
fn a_flipped_card_turned_face_up_stays_flipped() {
    let (mut g, mut d, a) = game();
    let si = a.slot as usize;
    let flip = Event::new(K::SetFace, 0)
        .with_a(a.to_u32())
        .with_c(1)
        .with_cause(gx_state::event::emit::face_change::FLIP);
    em(&mut g, &mut d, flip);
    assert_eq!(g.slots[si].face, 1);
    em(&mut g, &mut d, down(a));
    em(&mut g, &mut d, up(a));
    assert_ne!(g.slots[si].status & status::FLIPPED, 0);
    assert_eq!(g.slots[si].face, 1, "the flipped face");
}

/// D6: rollback restores both stamps and the header's counter.
#[test]
fn rollback_restores_the_stamps() {
    let (mut g, mut d, a) = game();
    let snap = g.clone();
    let armed = gx_alloc::check::arm();
    let h = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    emit::<Undo, (), St>(&mut g, &mut d, &mut (), &down(a), &[]).unwrap();
    emit::<Undo, (), St>(&mut g, &mut d, &mut (), &up(a), &[]).unwrap();
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), h, &mut [], &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!(*g == *snap, "store differs after rollback");
}
