//! Tests for `object_extra`, `spill_counters`, `revealed_hand_objects`,
//! `known_library_objects`, and `turn_history`.

use gx_encode::view::{Board, Object, ObjectExtra, Place, SeatView, StackKind, TurnHistory};
use gx_state::event::emit::cast_as;
use gx_state::event::{Event, EventKind as K, SEAT_NONE, push_ability, tally};
use gx_state::scratch::n4::Scratch;
use gx_state::zone::{self, status};
use gx_view::chars::{self, ch_flag};
use gx_view::derive::Buffer;
use gx_view::sba_cand::ty;
use gx_view::seat_view;

use super::{
    Dv, EXILED_CARD, LEGEND_CREATURE, N, SUB_GOBLIN, SUB_SHAMAN, SUB_WARRIOR, SUBTYPE_LORD, St,
    TestProg, create, em,
};

#[test]
fn object_extra_reads_chars_and_redacts_hidden_objects() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let bf = zone::battlefield(N);

    // Slot 0: seat 1's legendary creature on the battlefield.
    create(&mut g, &mut d, 0, bf, 1, LEGEND_CREATURE);
    // Slot 1: seat 1's subtype-granting enchantment on the battlefield.
    create(&mut g, &mut d, 1, bf, 1, SUBTYPE_LORD);
    // Slot 2: seat 1's card in exile hidden from seat 0 (`known = 1 << 1`,
    // non-public `ChEntry` carrying `LEGENDARY | WORLD` supertypes).
    create(&mut g, &mut d, 2, zone::exile(N), 1, EXILED_CARD);
    // Slot 3: seat 1's creature turned face-down on the battlefield (CR 708.2).
    create(&mut g, &mut d, 3, bf, 1, LEGEND_CREATURE);

    // Set non-public status bits, face, and facts_word on slots 0, 2, 3.
    g.slots[0].face = 1;
    g.slots[0].status |= status::TAPPED;
    g.facts[0] = 0xDEAD_BEEF_1234_5678;

    g.slots[2].face = 2;
    g.slots[2].status |= status::FLIPPED;
    g.slots[2].known = 1 << 1;
    g.facts[2] = 0xCAFE_BABE_0000_0001;

    let o3 = g.obj(3).expect("live").to_u32();
    em(
        &mut g,
        &mut d,
        Event::new(K::TurnFaceDown, 0).with_a(o3).with_cause(0),
    );
    g.slots[3].face = 1;
    g.facts[3] = 0x1122_3344_5566_7788;

    let st0 = g.slots[0].status;
    let st2 = g.slots[2].status;
    let st3 = g.slots[3].status;

    *d = Dv::ZERO;
    chars::pull(&*g, &mut *d, &TestProg, &mut *x).expect("chars");

    // Seat 1 (owner/controller) knows all four objects.
    let v1 = SeatView::new(Board::new(&mut *g, Some(d.view())), 1);
    let bf_objs: Vec<Object> = v1.objects().collect();
    assert_eq!(bf_objs.len(), 4);

    let e0 = v1.object_extra(0).expect("slot 0");
    assert_eq!(e0.face, 1);
    assert_eq!(e0.status_full, st0);
    assert_eq!(e0.supertypes, ty::LEGENDARY);
    assert_eq!(e0.n_sub, 3);
    assert_eq!(
        &e0.subtypes[..usize::from(e0.n_sub)],
        &[SUB_GOBLIN, SUB_WARRIOR, SUB_SHAMAN]
    );
    assert!(e0.all_creature_types);
    assert_ne!(e0.ch_flags & u16::from(ch_flag::ALL_CREATURE_TYPES), 0);
    assert_ne!(e0.ch_flags & u16::from(ch_flag::SUBTYPES), 0);
    assert_ne!(e0.ch_flags & u16::from(ch_flag::CANT_ATTACK), 0);
    assert_eq!(e0.stack_kind, StackKind::None);
    assert_eq!(e0.stack_source, None);
    assert_eq!(e0.stack_ability, 0);
    assert_eq!(e0.cast_x, 0);
    assert_eq!(e0.facts_word, 0xDEAD_BEEF_1234_5678);

    // Seat 1 also reads its own face-down exile card (slot 2 -> position 3: bf has 0,1,3; exile has 2).
    let exile_pos = v1
        .objects()
        .find(|o| o.place == Place::Exile)
        .expect("exile")
        .at;
    let e_exile_owner = v1.object_extra(exile_pos).expect("owner exile");
    assert_eq!(e_exile_owner.face, 2);
    assert_eq!(e_exile_owner.status_full, st2);
    assert_eq!(e_exile_owner.facts_word, 0xCAFE_BABE_0000_0001);
    assert_eq!(e_exile_owner.supertypes, ty::LEGENDARY | ty::WORLD);

    // Seat 0 (opponent):
    let v0 = SeatView::new(Board::new(&mut *g, Some(d.view())), 0);
    // Out-of-range position returns None.
    assert_eq!(v0.object_extra(99), None);

    // Face-down exile card (CR 406.3): completely redacted for seat 0.
    let e_exile_opp = v0.object_extra(exile_pos).expect("opp exile");
    assert_eq!(e_exile_opp.face, 0);
    assert_eq!(e_exile_opp.cast_as, 0);
    assert_eq!(e_exile_opp.status_full, st2 & seat_view::PUBLIC_STATUS);
    assert_eq!(e_exile_opp.status_full & status::FLIPPED, 0);
    assert_eq!(e_exile_opp.supertypes, 0);
    assert_eq!(e_exile_opp.subtypes, [0; 8]);
    assert_eq!(e_exile_opp.n_sub, 0);
    assert!(!e_exile_opp.all_creature_types);
    assert_eq!(e_exile_opp.ch_flags, 0);
    assert_eq!(e_exile_opp.facts_word, 0);

    // Face-down permanent on battlefield (slot 3 -> position 2):
    // identity fields (face, non-public status, facts_word) are redacted,
    // while public layer-4/6 effects on the face-down 2/2 creature stay readable.
    let fd_bf_pos = v0
        .objects()
        .find(|o| o.place == Place::Battlefield && !o.known)
        .expect("face-down permanent")
        .at;
    let e_fd_opp = v0.object_extra(fd_bf_pos).expect("opp face-down bf");
    assert_eq!(e_fd_opp.face, 0);
    assert_eq!(e_fd_opp.status_full, st3 & seat_view::PUBLIC_STATUS);
    assert_eq!(e_fd_opp.status_full & status::TRANSFORMED, 0);
    assert_eq!(e_fd_opp.facts_word, 0);
    // Public face-down creature got Warrior + Shaman + ALL_CREATURE_TYPES + CANT_ATTACK from SUBTYPE_LORD,
    // and NOT the hidden card's LEGENDARY supertype or GOBLIN subtype!
    assert_eq!(e_fd_opp.supertypes, 0);
    assert!(e_fd_opp.all_creature_types);
    assert_eq!(
        &e_fd_opp.subtypes[..usize::from(e_fd_opp.n_sub)],
        &[SUB_WARRIOR, SUB_SHAMAN]
    );
    assert_ne!(e_fd_opp.ch_flags & u16::from(ch_flag::CANT_ATTACK), 0);
}

/// Whether `v` knows the card of the object at position 1, and the card it reads there.
fn card_at_1(v: &SeatView) -> Option<(bool, u16)> {
    v.objects().find(|o| o.at == 1).map(|o| (o.known, o.card))
}

#[test]
fn object_extra_classifies_stack_objects_and_redacts_face_down_spell() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let bf = zone::battlefield(N);

    // Slot 0: permanent on battlefield (source of activated & triggered abilities).
    create(&mut g, &mut d, 0, bf, 0, 100);
    let src_ref = g.obj(0).expect("live").to_u32();

    // Slot 1: spell in seat 0's hand, pushed onto the stack as a normal spell with X=4.
    create(&mut g, &mut d, 1, zone::hand(0), 0, 101);
    let spell_ref = g.obj(1).expect("live").to_u32();
    em(
        &mut g,
        &mut d,
        Event::new(K::PushSpell, 0)
            .with_seat(0)
            .with_a(spell_ref)
            .with_b(77)
            .with_c(u32::from(cast_as::HALF) << 8 | 1),
    );
    g.slots[1].cast_x = 4;

    // Slot 2: activated ability on the stack from slot 0.
    em(
        &mut g,
        &mut d,
        Event::new(K::PushAbility, 0)
            .with_seat(0)
            .with_a(2)
            .with_b(src_ref)
            .with_c(88)
            .with_flags(push_ability::ACTIVATED_FLAG),
    );
    g.slots[2].cast_x = 3;

    // Slot 3: compiled triggered ability on the stack from slot 0.
    em(
        &mut g,
        &mut d,
        Event::new(K::PushAbility, 0)
            .with_seat(0)
            .with_a(3)
            .with_b(src_ref)
            .with_c(99)
            .with_flags(push_ability::PROGRAM_FLAG),
    );

    // Slot 4: sourceless triggered ability on the stack (`b = 0` -> `SOURCELESS`).
    em(
        &mut g,
        &mut d,
        Event::new(K::PushAbility, 0)
            .with_seat(0)
            .with_a(4)
            .with_b(0)
            .with_c(55),
    );

    // Slot 5: face-down spell pushed onto the stack by seat 1 (hidden from seat 0).
    create(&mut g, &mut d, 5, zone::hand(1), 1, 105);
    let fd_spell_ref = g.obj(5).expect("live").to_u32();
    em(
        &mut g,
        &mut d,
        Event::new(K::PushSpell, 0)
            .with_seat(1)
            .with_a(fd_spell_ref)
            .with_b(444)
            .with_c(u32::from(cast_as::FACE_DOWN) << 8),
    );
    g.slots[5].known = 1 << 1;
    g.slots[5].cast_x = 2;

    let v0 = SeatView::new(Board::new(&mut *g, None), 0);
    // Battlefield slot 0 is at position 0.
    let src_pos = 0u16;
    // Stack is top-first: slot 5 (pos 1), slot 4 (pos 2), slot 3 (pos 3), slot 2 (pos 4), slot 1 (pos 5).
    let stack_extras: Vec<ObjectExtra> = (1..=5)
        .map(|at| v0.object_extra(at).expect("stack obj"))
        .collect();

    // pos 1: face-down spell (unknown to seat 0)
    assert_eq!(stack_extras[0].stack_kind, StackKind::Spell);
    assert_eq!(stack_extras[0].cast_as, cast_as::FACE_DOWN);
    assert_eq!(stack_extras[0].stack_source, None);
    assert_eq!(stack_extras[0].stack_ability, 0);
    assert_eq!(stack_extras[0].cast_x, 0);

    // pos 2: sourceless triggered ability
    assert_eq!(stack_extras[1].stack_kind, StackKind::Triggered);
    assert_eq!(stack_extras[1].stack_source, None);
    assert_eq!(stack_extras[1].stack_ability, 55);

    // pos 3: compiled triggered ability from slot 0
    assert_eq!(stack_extras[2].stack_kind, StackKind::Triggered);
    assert_eq!(stack_extras[2].stack_source, Some(src_pos));
    assert_eq!(stack_extras[2].stack_ability, 99);

    // pos 4: activated ability from slot 0
    assert_eq!(stack_extras[3].stack_kind, StackKind::Activated);
    assert_eq!(stack_extras[3].stack_source, Some(src_pos));
    assert_eq!(stack_extras[3].stack_ability, 88);
    assert_eq!(stack_extras[3].cast_x, 3);

    // pos 5: normal spell (face 1, HALF, routine 77, X=4)
    assert_eq!(stack_extras[4].stack_kind, StackKind::Spell);
    assert_eq!(stack_extras[4].stack_source, None);
    assert_eq!(stack_extras[4].face, 1);
    assert_eq!(stack_extras[4].cast_as, cast_as::HALF);
    assert_eq!(stack_extras[4].stack_ability, 77);
    assert_eq!(stack_extras[4].cast_x, 4);

    // The opponent does not learn the card of the face-down spell.
    assert_eq!(card_at_1(&v0), Some((false, seat_view::UNKNOWN_CARD)));

    // The controller (seat 1) knows the card of its own face-down spell (CR 708.5) and sees
    // cast_x. The spell has none of the card's text (CR 708.2), so it has no routine to see.
    let v1 = SeatView::new(Board::new(&mut *g, None), 1);
    let fd_owner = v1.object_extra(1).expect("owner fd spell");
    assert_eq!(fd_owner.stack_kind, StackKind::Spell);
    assert_eq!(fd_owner.stack_ability, 0);
    assert_eq!(card_at_1(&v1), Some((true, 105)));
    assert_eq!(fd_owner.cast_x, 2);

    // CR 107.1b: a cost that took a creature of power -1 recorded that number, seen as 0.
    g.slots[2].cast_x = (-1i16).cast_unsigned();
    let v0 = SeatView::new(Board::new(&mut *g, None), 0);
    assert_eq!(v0.object_extra(4).expect("ability").cast_x, 0);
}

#[test]
fn spill_counters_walks_chain_and_guards_cycles() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let bf = zone::battlefield(N);
    create(&mut g, &mut d, 0, bf, 0, 100);
    create(&mut g, &mut d, 1, bf, 0, 101);

    let add = |g: &mut St, d: &mut Dv, slot: u32, kind: u32, count: u32| {
        let o = g.obj(slot as u16).expect("live").to_u32();
        let ev = Event::new(K::AddCounters, 0)
            .with_seat(SEAT_NONE)
            .with_a(o)
            .with_c(kind | (count << 8));
        em(g, d, ev);
    };
    // Slot 0: only 3 inline kinds -> no spill.
    for kind in 1..=3 {
        add(&mut g, &mut d, 0, kind, kind * 2);
    }
    // Slot 1: 3 inline + 2 spilled regular kinds + 1 keyword counter (always spills).
    for kind in 1..=5 {
        add(&mut g, &mut d, 1, kind, kind + 10);
    }
    add(&mut g, &mut d, 1, 0x81, 1);

    let v = SeatView::new(Board::new(&mut *g, None), 0);
    let mut s0 = Vec::new();
    v.spill_counters(0, |k, n| s0.push((k, n)));
    assert!(s0.is_empty(), "inline-only counters have no spill");

    let mut s1 = Vec::new();
    v.spill_counters(1, |k, n| s1.push((k, n)));
    assert_eq!(s1, vec![(4, 14), (5, 15), (0x81, 1)]);

    // Out-of-range position emits nothing.
    let mut bad = Vec::new();
    v.spill_counters(99, |k, n| bad.push((k, n)));
    assert!(bad.is_empty());

    // Corrupt cycle guard: wire the last cell back to the first cell.
    let head = g.slots[1].spill;
    let second = g.counter_spill[usize::from(head)].next;
    g.counter_spill[usize::from(second)].next = head;
    let v_cyc = SeatView::new(Board::new(&mut *g, None), 0);
    let mut cyc = Vec::new();
    v_cyc.spill_counters(1, |k, n| cyc.push((k, n)));
    assert_eq!(
        cyc,
        vec![(4, 14), (5, 15)],
        "cycle guard stops without looping or duplicating cells"
    );
}

#[test]
fn revealed_hand_and_known_library_enforce_sees_fence() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);

    // Seat 0 hand (should NEVER be emitted by revealed_hand_objects(0, ...)).
    create(&mut g, &mut d, 0, zone::hand(0), 0, 200);
    // Seat 1 hand: slot 1 hidden from seat 0, slot 2 revealed to seat 0, slot 3 hidden.
    create(&mut g, &mut d, 1, zone::hand(1), 1, 201);
    create(&mut g, &mut d, 2, zone::hand(1), 1, 202);
    create(&mut g, &mut d, 3, zone::hand(1), 1, 203);
    g.slots[2].known |= 1 << 0;

    // Seat 0 library (top-first: slot 10, 11, 12, 13): only 11 (pos 1) and 13 (pos 3) known to seat 0.
    create(&mut g, &mut d, 10, zone::library(0), 0, 300);
    create(&mut g, &mut d, 11, zone::library(0), 0, 301);
    create(&mut g, &mut d, 12, zone::library(0), 0, 302);
    create(&mut g, &mut d, 13, zone::library(0), 0, 303);
    g.slots[11].known |= 1 << 0;
    g.slots[13].known |= 1 << 0;

    // Seat 2 library (top-first: slot 20, 21): slot 20 (pos 0) known to seat 0 only.
    create(&mut g, &mut d, 20, zone::library(2), 2, 400);
    create(&mut g, &mut d, 21, zone::library(2), 2, 401);
    g.slots[20].known |= 1 << 0;

    let v0 = SeatView::new(Board::new(&mut *g, None), 0);

    // rel_seat == 0 emits nothing for revealed_hand_objects.
    let mut own_hand = Vec::new();
    v0.revealed_hand_objects(0, |o| own_hand.push(o));
    assert!(own_hand.is_empty());

    // rel_seat == 1 (seat 1) emits ONLY slot 2 (card 202), never hidden 201 or 203.
    let mut opp_hand = Vec::new();
    v0.revealed_hand_objects(1, |o| opp_hand.push(o));
    assert_eq!(opp_hand.len(), 1);
    assert_eq!(opp_hand[0].at, u16::MAX);
    assert_eq!(opp_hand[0].place, Place::Hand);
    assert_eq!(opp_hand[0].zone_seat, Some(1));
    assert!(opp_hand[0].known);
    assert_eq!(opp_hand[0].card, 202);

    // Out-of-range rel_seat emits nothing.
    let mut oob = Vec::new();
    v0.revealed_hand_objects(9, |o| oob.push(o));
    assert!(oob.is_empty());

    // Own library (rel_seat == 0): only pos 1 (card 301) and pos 3 (card 303).
    let mut own_lib = Vec::new();
    v0.known_library_objects(0, |pos, o| own_lib.push((pos, o)));
    assert_eq!(own_lib.len(), 2);
    assert_eq!(own_lib[0].0, 1);
    assert_eq!(own_lib[0].1.at, u16::MAX);
    assert_eq!(own_lib[0].1.place, Place::Library);
    assert_eq!(own_lib[0].1.zone_seat, Some(0));
    assert!(own_lib[0].1.known);
    assert_eq!(own_lib[0].1.card, 301);
    assert_eq!(own_lib[1].0, 3);
    assert_eq!(own_lib[1].1.card, 303);

    // Opponent library (rel_seat == 2): only pos 0 (card 400).
    let mut opp_lib = Vec::new();
    v0.known_library_objects(2, |pos, o| opp_lib.push((pos, o)));
    assert_eq!(opp_lib.len(), 1);
    assert_eq!(opp_lib[0].0, 0);
    assert_eq!(opp_lib[0].1.at, u16::MAX);
    assert_eq!(opp_lib[0].1.place, Place::Library);
    assert_eq!(opp_lib[0].1.zone_seat, Some(2));
    assert_eq!(opp_lib[0].1.card, 400);

    // Seat 3 has NO known bits on seat 1's hand or any library -> sees nothing!
    let v3 = SeatView::new(Board::new(&mut *g, None), 3);
    let mut s3_hand = Vec::new();
    for r in 0..N as u8 {
        v3.revealed_hand_objects(r, |o| s3_hand.push(o));
    }
    assert!(s3_hand.is_empty(), "seat 3 must see no hidden hand cards");

    let mut s3_lib = Vec::new();
    for r in 0..N as u8 {
        v3.known_library_objects(r, |pos, o| s3_lib.push((pos, o)));
    }
    assert!(s3_lib.is_empty(), "seat 3 must see no hidden library cards");
}

#[test]
fn turn_history_maps_relative_seats_correctly() {
    let mut g = Box::new(St::EMPTY);
    for s in 0..N {
        let base = ((s + 1) * 10) as u16;
        g.history[s][tally::LIFE_GAINED] = base + 1;
        g.history[s][tally::LIFE_LOST] = base + 2;
        g.history[s][tally::DRAWS] = base + 3;
        g.history[s][tally::CASTS] = base + 4;
        g.history[s][tally::CREATURES_DIED] = base + 5;
        g.history[s][tally::DAMAGE_TAKEN] = base + 6;
        g.history[s][tally::NONLAND_ENTERED] = base + 7;
    }

    for viewer in 0..N as u8 {
        let v = SeatView::new(Board::new(&mut *g, None), viewer);
        for rel in 0..N as u8 {
            let abs = (usize::from(viewer) + usize::from(rel)) % N;
            let base = ((abs + 1) * 10) as u16;
            assert_eq!(
                v.turn_history(rel),
                TurnHistory {
                    life_gained: base + 1,
                    life_lost: base + 2,
                    draws: base + 3,
                    casts: base + 4,
                    creatures_died: base + 5,
                    damage_taken: base + 6,
                    nonland_entered: base + 7,
                },
                "viewer {viewer}, rel {rel}, abs {abs}"
            );
        }
        // Out-of-range rel_seat yields default zeroes.
        assert_eq!(v.turn_history(N as u8), TurnHistory::default());
    }
}
