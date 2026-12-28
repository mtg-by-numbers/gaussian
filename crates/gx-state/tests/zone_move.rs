//! Zone segments, the store-side ZoneMove fold and its carry table.
//!
//! Design: docs/hld/01-store-identity-zones.md, "Records", "Algorithms"
//! (ZoneMove, carry table), "Invariants and verify"; D5, D20.

gx_alloc::install!();

use gx_state::store::ObjRef;
use gx_state::store::n4::{self, Store, ZONE_HEADER_IDX};
use gx_state::zone::{self, Cause, MoveError, Pos, status};

const N: usize = 4;
const BF: u8 = zone::battlefield(N);
const STACK: u8 = zone::stack(N);
const EXILE: u8 = zone::exile(N);
const COMMAND: u8 = zone::command(N);

/// 01's verify, store side: segments tile the order array without gaps, each
/// live slot is in exactly the segment its zone byte names, the tail is
/// empty, and the free bitmap is exactly the slots in zone `NONE`.
fn verify(st: &Store) {
    let zones = st.zones;
    let order = st.order;
    let mut at = 0usize;
    for h in &zones {
        assert_eq!(h.start as usize, at, "segments tile the order array");
        at += h.len as usize;
    }
    let live = st.slots.iter().filter(|s| s.zone != zone::NONE).count();
    assert_eq!(at, live);
    assert!(order[at..].iter().all(|&e| e == zone::END));
    for (i, s) in st.slots.iter().enumerate() {
        assert_eq!(
            zone::bit(&st.free, i),
            s.zone == zone::NONE,
            "free bitmap of slot {i}"
        );
        if s.zone != zone::NONE {
            let seg = st.zone_slots(s.zone);
            assert_eq!(seg.iter().filter(|&&x| x as usize == i).count(), 1);
        }
    }
    let mut seen = [0u8; 640];
    for &e in &order[..at] {
        seen[e as usize] += 1;
    }
    assert!(seen.iter().all(|&c| c <= 1));
}

/// Seat 0's library holds slots 0..k, top first.
fn library_of(k: u16) -> Store {
    let mut st = Store::EMPTY;
    for i in 0..k {
        st.create(i, 1000 + i, 0, 0, zone::library(0), Pos::Bottom)
            .unwrap();
    }
    st
}

/// Zone numbers and the dense header map (01, "Records"; 03 "Zone numbers").
#[test]
fn zone_header_map_is_dense() {
    assert_eq!(n4::ZONES, 45);
    for z in 0..=COMMAND {
        assert_eq!(ZONE_HEADER_IDX[z as usize], z);
    }
    assert_eq!(ZONE_HEADER_IDX[zone::ANTE as usize], 16);
    assert_eq!(ZONE_HEADER_IDX[68], 20);
    assert_eq!(ZONE_HEADER_IDX[80], 21);
    assert_eq!(ZONE_HEADER_IDX[80 + 16 * 5 + 3], 44);
    assert_eq!(ZONE_HEADER_IDX[84], zone::NONE);
    assert_eq!(ZONE_HEADER_IDX[COMMAND as usize + 1], zone::NONE);
    let used = ZONE_HEADER_IDX.iter().filter(|&&h| h != zone::NONE).count();
    assert_eq!(used, n4::ZONES);
    assert_eq!(zone::kind(zone::hand(2), N), zone::ZoneKind::Hand);
    assert_eq!(zone::kind(97, N), zone::ZoneKind::Junkyard);
}

/// Insert and remove keep every other object's order (CR 400.5, 401.1).
#[test]
fn segments_keep_order_on_insert_and_remove() {
    let armed = gx_alloc::check::arm();
    let mut st = library_of(5);
    assert_eq!(st.zone_slots(zone::library(0)), &[0, 1, 2, 3, 4]);
    st.create(9, 7, 0, 1, zone::library(1), Pos::Top).unwrap();
    st.zone_move(
        2,
        zone::library(0),
        zone::graveyard(0),
        Pos::Top,
        Cause::Mill,
    )
    .unwrap();
    assert_eq!(st.zone_slots(zone::library(0)), &[0, 1, 3, 4]);
    st.zone_move(
        2,
        zone::graveyard(0),
        zone::library(0),
        Pos::FromTop(3),
        Cause::Effect,
    )
    .unwrap();
    assert_eq!(st.zone_slots(zone::library(0)), &[0, 1, 3, 2, 4]);
    st.zone_move(
        0,
        zone::library(0),
        zone::library(1),
        Pos::FromTop(40),
        Cause::Effect,
    )
    .unwrap();
    assert_eq!(st.zone_slots(zone::library(1)), &[9, 0]);
    assert_eq!(st.zone_slots(zone::library(0)), &[1, 3, 2, 4]);
    verify(&st);
    assert_eq!(armed.disarm(), 0);
}

/// A creature with a +1/+1 counter, damage and a tap that dies and returns is
/// a new object with none of them; its card, owner, origin and commander
/// marker travel with it (CR 122.2, 400.7, D20), and it shows its main face
/// (CR 712.6a: the face up is face state, transient under D20).
#[test]
fn zone_move_resets_transient_and_keeps_physical_fields() {
    let armed = gx_alloc::check::arm();
    let mut st = Store::EMPTY;
    let a = st.create(4, 321, 1, 2, BF, Pos::Bottom).unwrap();
    {
        let s = &mut st.slots[4];
        s.counters_0 = (1 << 24) | 1;
        s.damage = 3;
        s.status = status::TAPPED | status::ATTACKING;
        s.set_controller(3);
        s.attached = ObjRef {
            slot: 1,
            incarnation: 1,
        }
        .to_u32();
        s.cast_x = 5;
        s.origin = 77;
        s.cmdr = 1;
    }
    let ts = st.slots[4].timestamp;
    let b = st
        .zone_move(4, BF, zone::graveyard(2), Pos::Top, Cause::Destroy)
        .unwrap();
    let s = st.slots[4];
    assert_eq!(b.incarnation, a.incarnation + 1);
    assert_eq!(
        (s.card, s.face, s.owner(), s.origin, s.cmdr),
        (321, 0, 2, 77, 1)
    );
    assert_eq!(
        (s.counters_0, s.damage, s.status, s.attached, s.cast_x),
        (0, 0, 0, 0, 0)
    );
    assert_eq!(s.controller(), 2);
    assert_eq!(s.zone, zone::graveyard(2));
    assert!(s.timestamp > ts);
    assert_eq!(s.known, 0b1111, "a graveyard is public");
    verify(&st);
    assert_eq!(armed.disarm(), 0);
}

/// A permanent spell that resolves keeps its cast values on the battlefield;
/// other moves from the stack do not (CR 400.7a to 400.7d, carry table).
#[test]
fn stack_to_battlefield_carries_cast_values() {
    let armed = gx_alloc::check::arm();
    let mut st = Store::EMPTY;
    st.create(1, 50, 0, 0, zone::hand(0), Pos::Bottom).unwrap();
    st.create(2, 51, 0, 0, zone::hand(0), Pos::Bottom).unwrap();
    st.push_spell(1).unwrap();
    st.push_spell(2).unwrap();
    assert_eq!(st.zone_slots(STACK), &[2, 1], "the newest spell is on top");
    for i in [1usize, 2] {
        st.slots[i].cast_x = 4;
        st.slots[i].cast_flags = 0x10;
        st.slots[i].targets_at = 9;
    }
    st.zone_move(1, STACK, BF, Pos::Bottom, Cause::Resolve)
        .unwrap();
    st.zone_move(2, STACK, zone::graveyard(0), Pos::Top, Cause::Counter)
        .unwrap();
    assert_eq!(
        (
            st.slots[1].cast_x,
            st.slots[1].cast_flags,
            st.slots[1].targets_at
        ),
        (4, 0x10, 0)
    );
    assert_eq!((st.slots[2].cast_x, st.slots[2].cast_flags), (0, 0));
    verify(&st);
    assert_eq!(armed.disarm(), 0);
}

/// A token bounced to a hand is still a token there, until it ceases to
/// exist; ceasing frees its slot (CR 111.7, 111.8).
#[test]
fn token_stays_a_token_until_it_ceases() {
    let armed = gx_alloc::check::arm();
    let mut st = Store::EMPTY;
    st.create(3, 60, 0, 1, BF, Pos::Bottom).unwrap();
    st.slots[3].status = status::TOKEN | status::TAPPED;
    st.slots[3].base = 0xAB;
    st.zone_move(3, BF, zone::hand(1), Pos::Bottom, Cause::Effect)
        .unwrap();
    assert_eq!(st.slots[3].status, status::TOKEN);
    assert_eq!(st.slots[3].base, 0xAB);
    assert_eq!(
        st.slots[3].known, 0b1111,
        "every seat saw which permanent went to the hand (CR 400.2)"
    );
    let gone = st
        .zone_move(3, zone::hand(1), zone::NONE, Pos::Top, Cause::Cease)
        .unwrap();
    assert_eq!(st.slots[3].zone, zone::NONE);
    assert_eq!(
        (st.slots[3].card, st.slots[3].status, st.slots[3].base),
        (0, 0, 0)
    );
    assert_eq!(st.slots[3].incarnation, gone.incarnation);
    assert!(zone::bit(&st.free, 3));
    verify(&st);
    assert_eq!(armed.disarm(), 0);
}

/// Exile to exile and command to command change no segment but make a new
/// object (CR 400.8 to 400.10, D5).
#[test]
fn same_zone_move_bumps_incarnation_only() {
    let armed = gx_alloc::check::arm();
    let mut st = Store::EMPTY;
    st.create(5, 1, 0, 0, EXILE, Pos::Bottom).unwrap();
    let a = st.create(6, 2, 0, 0, EXILE, Pos::Bottom).unwrap();
    let b = st
        .zone_move(6, EXILE, EXILE, Pos::Top, Cause::Exile)
        .unwrap();
    assert_eq!(st.zone_slots(EXILE), &[5, 6]);
    assert_eq!(b.incarnation, a.incarnation + 1);
    assert_eq!(st.resolve(a), None);
    st.create(7, 3, 0, 0, COMMAND, Pos::Bottom).unwrap();
    st.zone_move(7, COMMAND, COMMAND, Pos::Top, Cause::Effect)
        .unwrap();
    assert_eq!(st.zone_slots(COMMAND), &[7]);
    verify(&st);
    assert_eq!(armed.disarm(), 0);
}

/// Draw takes the top card into the hand as a new object; from an empty
/// library it moves nothing and sets the drew-from-empty flag (CR 121.1, 704.5b, D5).
#[test]
fn draw_moves_the_top_card_or_flags_an_empty_library() {
    let armed = gx_alloc::check::arm();
    let mut st = library_of(2);
    let top = st.obj(0).unwrap();
    let drawn = st.draw(0).unwrap().unwrap();
    assert_eq!(drawn.slot, 0);
    assert_eq!(st.resolve(top), None);
    assert_eq!(st.zone_slots(zone::hand(0)), &[0]);
    assert_eq!(st.slots[0].known, 0b0001);
    st.draw(0).unwrap();
    assert_eq!(st.zone_slots(zone::hand(0)), &[0, 1]);
    assert_eq!(st.seats[0].flags & zone::DREW_EMPTY, 0);
    assert_eq!(st.draw(0), Ok(None));
    assert_ne!(st.seats[0].flags & zone::DREW_EMPTY, 0);
    verify(&st);
    assert_eq!(armed.disarm(), 0);
}

/// A move whose arguments do not match the store does nothing (CR 400.7: the
/// object is not where the effect expects it; 03 causes `Create`, `Cease`).
#[test]
fn bad_moves_change_nothing() {
    let armed = gx_alloc::check::arm();
    let mut st = library_of(3);
    let before = st;
    let g = zone::graveyard(0);
    assert_eq!(
        st.zone_move(1, BF, g, Pos::Top, Cause::Destroy),
        Err(MoveError::NotInZone)
    );
    assert_eq!(
        st.zone_move(1, zone::library(0), zone::NONE, Pos::Top, Cause::Mill),
        Err(MoveError::BadCause)
    );
    assert_eq!(
        st.zone_move(1, zone::library(0), g, Pos::Top, Cause::Create),
        Err(MoveError::BadCause)
    );
    assert_eq!(
        st.zone_move(1, zone::library(0), 200, Pos::Top, Cause::Effect),
        Err(MoveError::BadZone)
    );
    assert_eq!(
        st.zone_move(700, zone::library(0), g, Pos::Top, Cause::Effect),
        Err(MoveError::BadSlot)
    );
    assert_eq!(st.create(1, 1, 0, 0, BF, Pos::Top), Err(MoveError::NotFree));
    assert!(st == before);
    assert_eq!(armed.disarm(), 0);
}

/// A move frees the slot's counter spill cells and clears it from every
/// locked set (CR 122.2; CR 611.2c, 400.7).
#[test]
fn zone_move_frees_spill_cells_and_locked_bits() {
    let armed = gx_alloc::check::arm();
    let mut st = Store::EMPTY;
    st.create(33, 9, 0, 0, BF, Pos::Bottom).unwrap();
    st.counter_spill[2].next = 5;
    st.counter_spill[5].next = zone::END;
    zone::set_bit(&mut st.counter_free, 2, false);
    zone::set_bit(&mut st.counter_free, 5, false);
    st.slots[33].spill = 2;
    zone::set_bit(&mut st.locked_free, 3, false);
    zone::set_bit(&mut st.locked[3], 33, true);
    zone::set_bit(&mut st.locked[3], 34, true);
    st.zone_move(33, BF, EXILE, Pos::Top, Cause::Exile).unwrap();
    assert!(zone::bit(&st.counter_free, 2) && zone::bit(&st.counter_free, 5));
    assert_eq!(st.slots[33].spill, zone::END);
    assert!(!zone::bit(&st.locked[3], 33));
    assert!(zone::bit(&st.locked[3], 34));
    assert_eq!(armed.disarm(), 0);
}

/// A full game's worth of moves keeps the verify invariants at both seat counts.
#[test]
fn many_moves_keep_segments_tiled() {
    let armed = gx_alloc::check::arm();
    let mut st = Store::EMPTY;
    for i in 0..400u16 {
        let seat = (i % 4) as usize;
        st.create(i, i, 0, seat as u8, zone::library(seat), Pos::Bottom)
            .unwrap();
    }
    let mut x: u32 = 12345;
    for _ in 0..2000 {
        x = x.wrapping_mul(1_103_515_245).wrapping_add(12345);
        let slot = ((x >> 8) % 400) as u16;
        let from = st.slots[slot as usize].zone;
        let to = ((x >> 20) % 16) as u8;
        st.zone_move(
            slot,
            from,
            to,
            Pos::FromTop(((x >> 4) % 7) as u16),
            Cause::Effect,
        )
        .unwrap();
    }
    verify(&st);
    let mut big = gx_state::store::n8::Store::EMPTY;
    let a = big
        .create(1023, 1, 0, 7, zone::hand(7), Pos::Bottom)
        .unwrap();
    assert_eq!(big.resolve(a), Some(1023));
    assert_eq!(big.zone_slots(zone::hand(7)), &[1023]);
    assert_eq!(armed.disarm(), 0);
}

/// `zone::relocate` is bit-for-bit identical to `zone::remove` followed by
/// `zone::insert` across every zone ordering (`hf < ht`, `hf > ht`,
/// `hf == ht`), empty/singleton zones, boundary indices, and 2,000 random
/// moves.
#[test]
fn relocate_matches_remove_then_insert_exhaustively() {
    // Helper: build tiled `order` and `zones` from zone lengths.
    let make = |lens: &[u16]| -> (Vec<u16>, Vec<zone::ZoneHeader>) {
        let total: usize = lens.iter().map(|&l| usize::from(l)).sum();
        let mut order = vec![zone::END; total + 8];
        let mut zones = Vec::with_capacity(lens.len());
        let mut at = 0u16;
        for &len in lens {
            zones.push(zone::ZoneHeader { start: at, len });
            for k in 0..len {
                order[(at + k) as usize] = 100 + at + k;
            }
            at += len;
        }
        (order, zones)
    };

    // Systematic shapes: empty zones, singletons, multi-element zones, gaps.
    let shapes: &[&[u16]] = &[
        &[1],
        &[4],
        &[1, 0, 1],
        &[2, 0, 0, 3],
        &[0, 1, 0, 2, 0],
        &[3, 1, 0, 2, 4, 0, 1],
    ];
    for &shape in shapes {
        let (base_order, base_zones) = make(shape);
        for hf in 0..shape.len() {
            for pf in 0..usize::from(shape[hf]) {
                for ht in 0..shape.len() {
                    let max_pt = usize::from(shape[ht]) + 2;
                    for pt in 0..=max_pt {
                        let (mut o1, mut z1) = (base_order.clone(), base_zones.clone());
                        let (mut o2, mut z2) = (base_order.clone(), base_zones.clone());

                        let r1 = zone::relocate(&mut o1, &mut z1, hf, pf, ht, pt);
                        let removed = zone::remove(&mut o2, &mut z2, hf, pf);
                        zone::insert(&mut o2, &mut z2, ht, pt, removed);

                        assert_eq!(r1, removed, "shape={shape:?} hf={hf} pf={pf} ht={ht} pt={pt}");
                        assert_eq!(o1, o2, "order shape={shape:?} hf={hf} pf={pf} ht={ht} pt={pt}");
                        assert_eq!(z1, z2, "zones shape={shape:?} hf={hf} pf={pf} ht={ht} pt={pt}");
                    }
                }
            }
        }
    }

    // Out-of-range inputs return END and leave state untouched.
    let (base_order, base_zones) = make(&[2, 0, 3]);
    for &(hf, pf, ht, pt) in &[(3, 0, 0, 0), (0, 0, 3, 0), (1, 0, 0, 0), (0, 2, 2, 0)] {
        let (mut o, mut z) = (base_order.clone(), base_zones.clone());
        assert_eq!(zone::relocate(&mut o, &mut z, hf, pf, ht, pt), zone::END);
        assert_eq!(o, base_order);
        assert_eq!(z, base_zones);
    }

    // 2,000 seeded random moves across all 45 n4 zones (zero allocations).
    let armed = gx_alloc::check::arm();
    let mut o1 = [zone::END; n4::S];
    let mut z1 = [zone::ZoneHeader::ZERO; n4::ZONES];
    let mut at = 0u16;
    let mut x: u32 = 0x5EED_1234;
    for (h, zh) in z1.iter_mut().enumerate() {
        x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let len = if h % 3 == 0 {
            0
        } else {
            ((x >> 16) % 12) as u16
        };
        *zh = zone::ZoneHeader { start: at, len };
        for k in 0..len {
            o1[(at + k) as usize] = at + k;
        }
        at += len;
    }
    let mut o2 = o1;
    let mut z2 = z1;
    for step in 0..2_000usize {
        x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let hf = (x as usize) % n4::ZONES;
        let len_f = z1[hf].len as usize;
        if len_f == 0 {
            continue;
        }
        x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let pf = (x as usize) % len_f;
        let ht = ((x >> 16) as usize) % n4::ZONES;
        let pt = ((x >> 8) as usize) % (z1[ht].len as usize + 3);

        let r1 = zone::relocate(&mut o1, &mut z1, hf, pf, ht, pt);
        let r2 = zone::remove(&mut o2, &mut z2, hf, pf);
        zone::insert(&mut o2, &mut z2, ht, pt, r2);
        assert_eq!(r1, r2, "step {step}");
        assert_eq!(o1, o2, "order step {step}");
        assert_eq!(z1, z2, "zones step {step}");
    }
    assert_eq!(armed.disarm(), 0);
}

/// `!locked_free` gating clears every live locked set on move (including
/// boundary sets 0 and 15) and restores them bit-for-bit on rollback.
#[test]
fn locked_free_gate_clears_and_rolls_back_live_sets() {
    use gx_state::event::emit::{emit, open_mark, rollback};
    use gx_state::event::{Event, EventKind as K};
    use gx_state::journal::Undo;

    let mut g = Box::new(Store::EMPTY);
    let mut d = Box::new(n4::Derived::ZERO);

    let obj = g.create(42, 7, 0, 0, BF, Pos::Bottom).unwrap();
    g.create(43, 8, 0, 0, BF, Pos::Bottom).unwrap();

    // Activate locked sets 0, 5, and 15 (edges + middle), leaving others free.
    for &set in &[0usize, 5, 15] {
        zone::set_bit(&mut g.locked_free, set, false);
        zone::set_bit(&mut g.locked[set], 42, true);
        zone::set_bit(&mut g.locked[set], 43, true);
    }

    let snap = *g;
    let h = open_mark::<Undo, (), _>(&mut *g, &()).unwrap();
    let ev = Event {
        kind: K::ZoneMove as u8,
        cause: Cause::Exile as u8,
        a: obj.to_u32(),
        b: 0,
        ..Event::ZERO
    }
    .with_c(zone::pack_dest(EXILE, Pos::Top));
    let moved = emit::<Undo, (), _>(&mut *g, &mut *d, &mut (), &ev, &[]).unwrap();
    assert_eq!(moved.slot, 42);

    // Slot 42 cleared in every live set; slot 43 preserved.
    for &set in &[0usize, 5, 15] {
        assert!(!zone::bit(&g.locked[set], 42), "set {set} cleared");
        assert!(zone::bit(&g.locked[set], 43), "set {set} kept 43");
    }

    // Rollback restores exact store state including all live locked sets and order.
    let mut keeps = [Event::ZERO; 4];
    let n = rollback::<Undo, (), _>(&mut *g, &mut *d, &mut (), h, &mut keeps, &[]).unwrap();
    assert_eq!(n, 0);
    assert!(*g == snap, "rollback must restore store bit-for-bit");

    // Also verify a move with zero live locked sets works and leaves locked untouched.
    for &set in &[0usize, 5, 15] {
        g.locked[set].fill(0);
        zone::set_bit(&mut g.locked_free, set, true);
    }
    let h2 = open_mark::<Undo, (), _>(&mut *g, &()).unwrap();
    let snap2 = *g;
    let _ = emit::<Undo, (), _>(&mut *g, &mut *d, &mut (), &ev, &[]).unwrap();
    assert_eq!(g.zone_slots(EXILE), &[42]);
    let _ = rollback::<Undo, (), _>(&mut *g, &mut *d, &mut (), h2, &mut keeps, &[]).unwrap();
    assert_eq!(g.zone_slots(BF), snap2.zone_slots(BF));
    assert_eq!(g.zone_slots(EXILE), snap2.zone_slots(EXILE));
    assert_eq!(g.slots[42], snap2.slots[42]);
}
