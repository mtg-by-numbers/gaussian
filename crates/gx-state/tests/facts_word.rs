//! The facts word and the seat facts record (D-ARCH1; 01 "Facts word and seat
//! facts"): `Designate` / `Undesignate` write them through the registry, a
//! zone move carries bits 0 to 27 from the stack to the battlefield and
//! clears the word anywhere else (CR 400.7), and rollback restores each write.
//!
//! Design: docs/hld/01-store-identity-zones.md, "Facts word and seat facts".

gx_alloc::install!();

use gx_state::event::{EmitError, Event, EventKind as K, counter, designation as des, emit};
use gx_state::event::{open_mark, rollback};
use gx_state::facts::{self, At, CARRY_MASK, OBJECT};
use gx_state::journal::{Capacity, NoJournal, UndoRec, region};
use gx_state::rng::Xoshiro256;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, FREE_SLOT, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;

fn em(g: &mut St, d: &mut Dv, ev: Event) -> Result<ObjRef, EmitError> {
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[])
}

/// An empty four-seat game with a hand card (slot 0), a battlefield permanent
/// (slot 1) and a graveyard card (slot 2), all seat 0's.
fn game() -> (Box<St>, Box<Dv>) {
    let mut g = Box::new(St::EMPTY);
    g.set_rng(&Xoshiro256::from_seed(5));
    let mut d = Box::new(Dv::ZERO);
    for (slot, z) in [
        (0u32, zone::hand(0)),
        (1, zone::battlefield(4)),
        (2, zone::graveyard(0)),
    ] {
        let ev =
            Event::zone_move(0, slot, pack_dest(z, Pos::Bottom), Cause::Create).with_b(100 + slot);
        em(&mut g, &mut d, ev).unwrap();
    }
    (g, d)
}

fn obj(g: &St, slot: u16) -> u32 {
    g.obj(slot).unwrap().to_u32()
}

/// Moves the hand card (slot 0) onto the stack.
fn cast(g: &mut St, d: &mut Dv) -> u32 {
    let a = obj(g, 0);
    em(g, d, Event::new(K::PushSpell, 1).with_a(a)).unwrap();
    obj(g, 0)
}

fn designate(on: bool, a: u32, id: u8, value: u32) -> Event {
    let k = if on { K::Designate } else { K::Undesignate };
    Event::new(k, 1)
        .with_a(a)
        .with_c(u32::from(id) | value << 8)
}

fn is_bad(r: Result<ObjRef, EmitError>) -> bool {
    matches!(r, Err(EmitError::BadOperand(_)))
}

/// (a) A stack flag sets its bit on a spell and is refused on a permanent.
#[test]
fn a_stack_flag_sets_its_bit_on_a_spell_only() {
    let (mut g, mut d) = game();
    let perm = obj(&g, 1);
    assert!(is_bad(em(
        &mut g,
        &mut d,
        designate(true, perm, des::GIFT, 0)
    )));
    assert_eq!(g.facts[1], 0);
    let spell = cast(&mut g, &mut d);
    em(&mut g, &mut d, designate(true, spell, des::GIFT, 0)).unwrap();
    assert_eq!(g.facts[0], 1 << 8);
    // Designating a set flag again is not an error.
    em(&mut g, &mut d, designate(true, spell, des::GIFT, 0)).unwrap();
    assert_eq!(g.facts[0], 1 << 8);
    em(&mut g, &mut d, designate(false, spell, des::GIFT, 0)).unwrap();
    assert_eq!(g.facts[0], 0);
}

/// (b) A value field takes 1 to its range and nothing else.
#[test]
fn a_value_field_refuses_zero_and_out_of_range() {
    let (mut g, mut d) = game();
    let spell = cast(&mut g, &mut d);
    em(&mut g, &mut d, designate(true, spell, des::REF_SEAT, 3)).unwrap();
    assert_eq!(g.facts[0], 3 << 24);
    assert!(is_bad(em(
        &mut g,
        &mut d,
        designate(true, spell, des::REF_SEAT, 0)
    )));
    assert!(is_bad(em(
        &mut g,
        &mut d,
        designate(true, spell, des::REF_SEAT, 5)
    )));
    assert!(is_bad(em(
        &mut g,
        &mut d,
        designate(true, spell, des::ALT_COST, 32)
    )));
    assert!(is_bad(em(
        &mut g,
        &mut d,
        designate(true, spell, des::SPENT, 64)
    )));
    assert_eq!(g.facts[0], 3 << 24);
}

/// (c) A battlefield flag sets bit 32 on a permanent, `Undesignate` clears
/// it, and a card in hand refuses it.
#[test]
fn a_battlefield_flag_needs_a_permanent() {
    let (mut g, mut d) = game();
    let perm = obj(&g, 1);
    em(&mut g, &mut d, designate(true, perm, des::MONSTROUS, 0)).unwrap();
    assert_eq!(g.facts[1], 1 << 32);
    em(&mut g, &mut d, designate(false, perm, des::MONSTROUS, 0)).unwrap();
    assert_eq!(g.facts[1], 0);
    let hand = obj(&g, 0);
    assert!(is_bad(em(
        &mut g,
        &mut d,
        designate(true, hand, des::MONSTROUS, 0)
    )));
    assert_eq!(g.facts[0], 0);
}

/// (d) Stack to battlefield keeps bits 0 to 27 and drops the rest; any other
/// move clears the word (CR 400.7).
#[test]
fn a_move_carries_the_spells_bits_and_clears_the_rest() {
    let (mut g, mut d) = game();
    let spell = cast(&mut g, &mut d);
    for (id, v) in [(des::ALT_COST, 3), (des::CAST_FROM, 2), (des::SPENT, 5)] {
        em(&mut g, &mut d, designate(true, spell, id, v)).unwrap();
    }
    em(&mut g, &mut d, designate(true, spell, des::BUYBACK, 0)).unwrap();
    em(&mut g, &mut d, designate(true, spell, des::REF_SEAT, 2)).unwrap();
    let kept = g.facts[0];
    assert_eq!(kept, 3 | 2 << 5 | 1 << 13 | 5 << 16 | 2 << 24);
    // Bits past 27 cannot be set on the stack by an event: poke them.
    g.facts[0] = kept | !CARRY_MASK;
    let to_bf = Event::zone_move(
        1,
        spell,
        pack_dest(zone::battlefield(4), Pos::Bottom),
        Cause::Resolve,
    );
    em(&mut g, &mut d, to_bf).unwrap();
    assert_eq!(g.facts[0], kept);
    let perm = obj(&g, 0);
    em(&mut g, &mut d, designate(true, perm, des::MONSTROUS, 0)).unwrap();
    em(&mut g, &mut d, designate(true, perm, des::ECHO_SEAT, 1)).unwrap();
    assert_ne!(g.facts[0], kept);
    let to_gy = Event::zone_move(
        1,
        perm,
        pack_dest(zone::graveyard(0), Pos::Top),
        Cause::Destroy,
    );
    em(&mut g, &mut d, to_gy).unwrap();
    assert_eq!(g.facts[0], 0);
    // Battlefield to hand, and hand to stack, clear too.
    g.facts[0] = u64::MAX;
    let back = obj(&g, 0);
    em(&mut g, &mut d, Event::new(K::PushSpell, 1).with_a(back)).unwrap();
    assert_eq!(g.facts[0], 0);
}

/// (e) Rollback restores the word exactly after each of (a) to (d).
#[test]
fn rollback_restores_the_word_byte_for_byte() {
    type Step = fn(&mut St, &mut Dv);
    let steps: [Step; 4] = [
        |g, d| {
            let s = cast(g, d);
            em(g, d, designate(true, s, des::GIFT, 0)).unwrap();
        },
        |g, d| {
            let s = cast(g, d);
            em(g, d, designate(true, s, des::REF_SEAT, 3)).unwrap();
        },
        |g, d| {
            let p = obj(g, 1);
            em(g, d, designate(true, p, des::MONSTROUS, 0)).unwrap();
            em(g, d, designate(false, p, des::MONSTROUS, 0)).unwrap();
        },
        |g, d| {
            let s = cast(g, d);
            em(g, d, designate(true, s, des::ALT_COST, 9)).unwrap();
            let mv = Event::zone_move(
                1,
                s,
                pack_dest(zone::battlefield(4), Pos::Bottom),
                Cause::Resolve,
            );
            em(g, d, mv).unwrap();
            let p = obj(g, 0);
            em(g, d, designate(true, p, des::ECHO_SEAT, 2)).unwrap();
            let gy = Event::zone_move(
                1,
                p,
                pack_dest(zone::graveyard(0), Pos::Top),
                Cause::Destroy,
            );
            em(g, d, gy).unwrap();
        },
    ];
    for (i, step) in steps.iter().enumerate() {
        let (mut g, mut d) = game();
        let snap = *g;
        let m = open_mark::<NoJournal, (), St>(&mut g, &()).unwrap();
        step(&mut g, &mut d);
        assert!(*g != snap, "step {i} changed the store");
        rollback::<NoJournal, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
        assert!(*g == snap, "step {i}: rollback is byte-equal");
    }
}

/// (f) A seat fact writes its record and rolls back.
#[test]
fn a_seat_fact_writes_the_record_and_rolls_back() {
    let (mut g, mut d) = game();
    let snap = *g;
    let m = open_mark::<NoJournal, (), St>(&mut g, &()).unwrap();
    let ev = Event::new(K::Designate, 1)
        .with_seat(2)
        .with_c(u32::from(des::TURNS_TAKEN) | 7 << 8);
    em(&mut g, &mut d, ev).unwrap();
    assert_eq!(g.seat_facts[2].turns_taken, 7);
    assert_eq!(g.seat_facts[1].turns_taken, 0);
    // Tickets are counters (CR 107.17), and so is experience (CR 122.1): `AddCounters` alone writes them.
    let bad = Event::new(K::Designate, 1)
        .with_seat(2)
        .with_c(u32::from(des::TICKETS) | 3 << 8);
    assert!(is_bad(em(&mut g, &mut d, bad)));
    let ev = Event::new(K::AddCounters, 1)
        .with_seat(2)
        .with_c(u32::from(counter::TICKETS) | 300 << 8);
    em(&mut g, &mut d, ev).unwrap();
    assert_eq!(g.seat_facts[2].tickets, 300);
    let xp = Event::new(K::Designate, 1)
        .with_seat(2)
        .with_c(u32::from(des::EXPERIENCE) | 3 << 8);
    assert!(is_bad(em(&mut g, &mut d, xp)));
    let put = |k| {
        Event::new(k, 1)
            .with_seat(2)
            .with_c(u32::from(counter::EXPERIENCE) | 3 << 8)
    };
    em(&mut g, &mut d, put(K::AddCounters)).unwrap();
    em(&mut g, &mut d, put(K::AddCounters)).unwrap();
    assert_eq!(g.seat_facts[2].experience, 6);
    em(&mut g, &mut d, put(K::RemoveCounters)).unwrap();
    let seen = |s| counter::of_seat(&g.seats, &g.seat_facts, s, counter::EXPERIENCE);
    assert_eq!((seen(1), seen(2)), (0, 3));
    let big = Event::new(K::Designate, 1)
        .with_seat(2)
        .with_c(u32::from(des::ROOM) | 300 << 8);
    assert!(is_bad(em(&mut g, &mut d, big)));
    rollback::<NoJournal, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert!(*g == snap);
    assert_eq!(g.seat_facts[2].turns_taken, 0);
}

/// (g) Every registered object entry, in its zone, sets exactly its field.
#[test]
fn every_object_entry_sets_exactly_its_field() {
    assert!(OBJECT.len() >= 20);
    for e in OBJECT {
        let (mut g, mut d) = game();
        let a = match e.at {
            At::Battlefield => obj(&g, 1),
            At::Stack | At::StackOrBattlefield => cast(&mut g, &mut d),
            At::Graveyard => obj(&g, 2),
        };
        let si = ObjRef::from_u32(a).slot as usize;
        em(&mut g, &mut d, designate(true, a, e.id, 1)).unwrap();
        let want = facts::put(0, e.field, 1);
        assert_eq!(g.facts[si], want, "entry {} sets exactly its field", e.id);
        assert_ne!(want, 0);
        // Wrong zone: the other of stack and battlefield refuses.
        let other = match e.at {
            At::Battlefield => cast(&mut g, &mut d),
            At::Stack | At::Graveyard => obj(&g, 1),
            At::StackOrBattlefield => 0,
        };
        if other != 0 {
            assert!(
                is_bad(em(&mut g, &mut d, designate(true, other, e.id, 1))),
                "entry {}",
                e.id
            );
        }
    }
}

/// #1456 item 1 (atomicity half): when `ZoneMove(Cause::Create)` fails in
/// `facts_move_save` due to mark-buffer capacity exhaustion, `slots[si]`
/// (`card`, `face`, `owner`) must remain completely untouched (`FREE_SLOT`).
#[test]
fn zone_move_create_is_atomic_when_facts_save_hits_capacity() {
    let (mut g, mut d) = game();
    let si: usize = 5;
    assert_eq!(g.slots[si], FREE_SLOT);
    let create_ev = Event::zone_move(
        1,
        si as u32,
        pack_dest(zone::battlefield(4), Pos::Bottom),
        Cause::Create,
    )
    .with_b(777u32 | (1u32 << 16) | (2u32 << 24));

    // Measure exact mark-buffer bytes consumed by `journal_move` alone (facts == 0).
    let m0 = open_mark::<NoJournal, (), St>(&mut g, &()).unwrap();
    let h0 = g.mark_buffer.head();
    em(&mut g, &mut d, create_ev).unwrap();
    let move_bytes = g.mark_buffer.head() - h0;
    rollback::<NoJournal, (), St>(&mut g, &mut d, &mut (), m0, &mut [], &[]).unwrap();
    assert_eq!(g.slots[si], FREE_SLOT);

    // Fill mark buffer under a fresh mark so `journal_move` fits exactly, leaving
    // 0 bytes free when `facts_move_save` tries to push its 16-byte FACTS record.
    let _m1 = open_mark::<NoJournal, (), St>(&mut g, &()).unwrap();
    let rec = UndoRec {
        region: region::FACTS,
        target: 0,
        offset: 0,
        len: 0,
        event: 0,
    };
    let big = [0u8; 248];
    let small = [0u8; 8];
    while g.mark_buffer.free() > move_bytes {
        let rem = g.mark_buffer.free() - move_bytes;
        if rem >= 256 {
            g.mark_buffer.push(rec, &big).unwrap();
        } else if rem >= 16 {
            g.mark_buffer.push(rec, &small).unwrap();
        } else {
            assert_eq!(rem, 8);
            g.mark_buffer.push(rec, &[]).unwrap();
        }
    }
    assert_eq!(g.mark_buffer.free(), move_bytes);

    // Non-zero facts word on free slot `si` forces `facts_move_save` -> `save_facts`.
    g.facts[si] = 1;
    let err = em(&mut g, &mut d, create_ev).unwrap_err();
    assert!(
        matches!(err, EmitError::Capacity(c) if c.what == Capacity::Undo),
        "expected Undo capacity error, got {err:?}"
    );
    assert_eq!(
        g.slots[si],
        FREE_SLOT,
        "failed ZoneMove(Create) must leave slots[si] untouched (got card={}, face={}, owner={})",
        g.slots[si].card,
        g.slots[si].face,
        g.slots[si].owner()
    );
}

/// (h) Graveyard arrival (`ARRIVED`, bits 61-63, id 53, `At::Graveyard`):
/// designates codes 1..=7 in any seat's graveyard, refuses 0/8 and non-graveyard
/// zones, clears on `Undesignate` and on any zone move (CR 400.7), and rolls back.
#[test]
fn arrived_designates_in_graveyard_only_and_clears_on_move_and_rollback() {
    let (mut g, mut d) = game();
    // Put a card in a library (slot 3) and another seat's graveyard (slot 4).
    for (slot, z) in [(3u32, zone::library(0)), (4, zone::graveyard(2))] {
        let ev =
            Event::zone_move(0, slot, pack_dest(z, Pos::Bottom), Cause::Create).with_b(100 + slot);
        em(&mut g, &mut d, ev).unwrap();
    }
    let gy0 = obj(&g, 2);
    let gy2 = obj(&g, 4);
    for v in [
        facts::arrived::BATTLEFIELD,
        facts::arrived::LIBRARY,
        facts::arrived::OTHER,
        facts::arrived::MILLED,
        facts::arrived::DISCARDED,
    ] {
        em(&mut g, &mut d, designate(true, gy0, des::ARRIVED, u32::from(v))).unwrap();
        assert_eq!(facts::get(g.facts[2], facts::ARRIVED), u64::from(v));
    }
    // Any seat's graveyard is accepted; 0 and 8 are refused.
    em(&mut g, &mut d, designate(true, gy2, des::ARRIVED, 2)).unwrap();
    assert_eq!(facts::get(g.facts[4], facts::ARRIVED), 2);
    assert!(is_bad(em(&mut g, &mut d, designate(true, gy0, des::ARRIVED, 0))));
    assert!(is_bad(em(&mut g, &mut d, designate(true, gy0, des::ARRIVED, 8))));
    // Battlefield, hand, library, and stack refuse it.
    let (hand, bf, lib) = (obj(&g, 0), obj(&g, 1), obj(&g, 3));
    for wrong in [hand, bf, lib] {
        assert!(is_bad(em(&mut g, &mut d, designate(true, wrong, des::ARRIVED, 1))));
    }
    let spell = cast(&mut g, &mut d);
    assert!(is_bad(em(&mut g, &mut d, designate(true, spell, des::ARRIVED, 1))));
    // Undesignate clears back to 0, and rollback restores byte-equally.
    let snap = *g;
    let m = open_mark::<NoJournal, (), St>(&mut g, &()).unwrap();
    em(&mut g, &mut d, designate(false, gy0, des::ARRIVED, 0)).unwrap();
    assert_eq!(facts::get(g.facts[2], facts::ARRIVED), 0);
    rollback::<NoJournal, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert!(*g == snap, "rollback restores ARRIVED byte-equally");
    // Moving out of the graveyard clears ARRIVED (CR 400.7).
    let to_hand = Event::zone_move(1, gy0, pack_dest(zone::hand(0), Pos::Top), Cause::Effect);
    em(&mut g, &mut d, to_hand).unwrap();
    assert_eq!(facts::get(g.facts[2], facts::ARRIVED), 0);
}
