//! The sticker pool and the status bit `STICKERED` (CR 123.3, 123.5, 400.7m): after every fold and every undo the bit
//! of a slot is set exactly when a row in use names its object.
gx_alloc::install!();
use gx_state::event::emit::sticker::{operand, rows};
use gx_state::event::verify::StoreFacets;
use gx_state::event::{EmitError, Event, EventKind as K, WRITES, emit, open_mark, rollback};
use gx_state::journal::Undo;
use gx_state::store::{ObjRef, n4, resolve};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};

type St = n4::Store;
type Dv = n4::Derived;

fn em(g: &mut St, d: &mut Dv, ev: Event) -> Result<ObjRef, EmitError> {
    let before = *g;
    let r = emit::<Undo, (), St>(g, d, &mut (), &ev, &[]);
    match r {
        Ok(_) => assert_eq!(before.touched(g) & !WRITES[ev.kind as usize], 0),
        Err(_) => assert!(before == *g, "a failed fold wrote"),
    }
    bit_is_pool(g);
    r
}

fn bit_is_pool(g: &St) {
    let mut named: Vec<u16> = rows(&g.stickers, &g.stickers_free)
        .map(|(i, r)| resolve(&g.slots, ObjRef::from_u32(r.obj)).unwrap_or_else(|| panic!("row {i}")))
        .collect();
    named.sort_unstable();
    named.dedup();
    let on = |i: &u16| g.slots[usize::from(*i)].status & status::STICKERED != 0;
    let bits: Vec<u16> = (0..g.slots.len() as u16).filter(on).collect();
    assert_eq!(bits, named);
}

/// Two permanents of seat 0 and one of seat 1, a sticker on each of seat 0's.
fn game() -> (Box<St>, Box<Dv>, [u32; 3]) {
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
    let mut objs = [0; 3];
    for (slot, owner) in [(0u32, 0u8), (1, 0), (2, 1)] {
        let to = pack_dest(zone::battlefield(4), Pos::Bottom);
        let card = 7 + slot;
        let made = Event::zone_move(1, slot | card << 16, to, Cause::Create)
            .with_b(card | u32::from(owner) << 24);
        objs[slot as usize] = em(&mut g, &mut d, made).expect("made").to_u32();
    }
    (g, d, objs)
}

fn put(obj: u32, sheet: u16, number: u8, place: u32) -> Event {
    Event::new(K::StickerPut, 1)
        .with_seat(0)
        .with_a(obj)
        .with_b(place)
        .with_c(operand(sheet, number))
}

fn go(b: u16, obj: u32, z: u8) -> Event {
    let cause = if z == zone::NONE { Cause::Cease } else { Cause::Destroy };
    Event::zone_move(b, obj, pack_dest(z, Pos::Top), cause)
}

#[test]
fn a_sticker_goes_with_its_object_to_public_zones_alone() {
    let n = 4;
    for (z, stays) in [
        (zone::graveyard(0), true),
        (zone::exile(n), true),
        (zone::command(n), true),
        (zone::hand(0), false),
        (zone::library(0), false),
        (zone::NONE, false),
    ] {
        let (mut g, mut d, [a, b, _]) = game();
        for ev in [put(a, 40, 0, 1), put(b, 40, 1, 0), put(a, 40, 8, 0)] {
            em(&mut g, &mut d, ev).expect("put");
        }
        assert_eq!(rows(&g.stickers, &g.stickers_free).count(), 3);
        let snap = *g;
        let m = open_mark::<Undo, (), St>(&mut *g, &()).expect("mark");
        let to = em(&mut g, &mut d, go(2, a, z)).expect("moved");
        let left: Vec<_> = rows(&g.stickers, &g.stickers_free).map(|(_, r)| *r).collect();
        assert_eq!(left.len(), if stays { 3 } else { 1 }, "zone {z}");
        let moved: Vec<_> = left.iter().filter(|r| r.obj == to.to_u32()).collect();
        assert_eq!(moved.len(), if stays { 2 } else { 0 });
        // CR 123.6c, 613.7k: the order and the place of each are kept.
        assert!(moved.windows(2).all(|w| w[0].ts < w[1].ts));
        assert!(!stays || moved.iter().any(|r| r.value == 1));
        rollback::<Undo, (), St>(&mut *g, &mut *d, &mut (), m, &mut [], &[]).expect("undone");
        assert!(*g == snap, "zone {z}: the undo is byte-equal");
    }
}

#[test]
fn a_full_pool_stops_and_writes_nothing() {
    let (mut g, mut d, [a, ..]) = game();
    let size = g.stickers.len();
    assert_eq!(size, 32);
    for i in 0..size {
        em(&mut g, &mut d, put(a, i as u16 + 1, 3, 0)).expect("room");
    }
    let full = em(&mut g, &mut d, put(a, 99, 3, 0));
    let Err(EmitError::Capacity(what)) = full else {
        panic!("{full:?}");
    };
    assert!(format!("{what:?}").contains("Stickers"), "{what:?}");
    // The object goes to a hidden zone: every row is free again.
    em(&mut g, &mut d, go(3, a, zone::hand(0))).expect("moved");
    assert_eq!(rows(&g.stickers, &g.stickers_free).count(), 0);
}

#[test]
fn a_put_that_names_nothing_is_refused() {
    let (mut g, mut d, [a, _, theirs]) = game();
    let hand = em(&mut g, &mut d, go(2, a, zone::hand(0))).expect("moved").to_u32();
    for (what, obj) in [("gone", a), ("in a hand", hand), ("of another player", theirs)] {
        assert!(em(&mut g, &mut d, put(obj, 40, 0, 0)).is_err(), "{what}");
    }
}
