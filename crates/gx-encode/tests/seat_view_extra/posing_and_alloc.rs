//! Tests for `posing_context` and zero-alloc verification of all extra getters.

use core::mem::offset_of;

use gx_core::control::choose::kind as ck;
use gx_core::control::{FrameKind, Topic};
use gx_encode::view::{Board, PosingContext, SeatView};
use gx_state::event::emit::{combat_at, combat_role, frame};
use gx_state::event::{Event, EventKind as K, SEAT_NONE};
use gx_state::scratch::n4::Scratch;
use gx_state::store::d04_control_stack::{FrameChoose, FrameResolve};
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::store::d10_combat::FrameDamage;
use gx_state::zone;
use gx_view::chars;
use gx_view::derive::Buffer;
use gx_view::sba_cand::ty;

use super::{Dv, LEGEND_CREATURE, N, St, TestProg, create, em, pending, write_frame};

#[test]
fn posing_context_extracts_source_choose_kind_and_cursor() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let bf = zone::battlefield(N);
    let stack = zone::stack(N);

    // Battlefield slot 0 (pos 0), battlefield slot 1 (pos 1), stack slot 2 (pos 2).
    create(&mut g, &mut d, 0, bf, 0, 100);
    create(&mut g, &mut d, 1, bf, 0, 101);
    create(&mut g, &mut d, 2, stack, 0, 102);
    let ref0 = g.obj(0).expect("live").to_u32();
    let ref1 = g.obj(1).expect("live").to_u32();
    let ref2 = g.obj(2).expect("live").to_u32();

    // 1. Cast frame (pos 2, cursor 2).
    let mut cast_body = [0u8; CastFrame::SIZE - frame::HEADER];
    cast_body[offset_of!(CastFrame, obj) - frame::HEADER
        ..offset_of!(CastFrame, obj) - frame::HEADER + 4]
        .copy_from_slice(&ref2.to_le_bytes());
    cast_body[offset_of!(CastFrame, cursor) - frame::HEADER] = 2;
    write_frame(
        &mut g,
        0,
        FrameKind::Cast,
        CastFrame::SIZE,
        2,
        frame::NONE_BELOW,
        &cast_body,
    );
    let v = SeatView::new(Board::new(&mut *g, None), 0);
    assert_eq!(
        v.posing_context(&pending(0, Topic::Target)),
        PosingContext {
            source_object: Some(2),
            choose_kind: u8::MAX,
            cursor: 2,
            ..PosingContext::default()
        }
    );

    // 2. Activate frame (pos 0, cursor 1).
    let mut act_body = [0u8; CastFrame::SIZE - frame::HEADER];
    act_body[offset_of!(CastFrame, obj) - frame::HEADER
        ..offset_of!(CastFrame, obj) - frame::HEADER + 4]
        .copy_from_slice(&ref0.to_le_bytes());
    act_body[offset_of!(CastFrame, cursor) - frame::HEADER] = 1;
    write_frame(
        &mut g,
        0,
        FrameKind::Activate,
        CastFrame::SIZE,
        2,
        frame::NONE_BELOW,
        &act_body,
    );
    let v = SeatView::new(Board::new(&mut *g, None), 0);
    assert_eq!(
        v.posing_context(&pending(0, Topic::Target)),
        PosingContext {
            source_object: Some(0),
            choose_kind: u8::MAX,
            cursor: 1,
            ..PosingContext::default()
        }
    );

    // 3. Resolve frame (pos 2) with a Choose frame above it (ckind = OBJECT, picked = 1)
    //    and a nested Choose(PLAYER) above that.
    let mut res_body = [0u8; FrameResolve::SIZE - frame::HEADER];
    res_body[offset_of!(FrameResolve, obj) - frame::HEADER
        ..offset_of!(FrameResolve, obj) - frame::HEADER + 4]
        .copy_from_slice(&ref2.to_le_bytes());
    write_frame(
        &mut g,
        0,
        FrameKind::Resolve,
        FrameResolve::SIZE,
        0,
        frame::NONE_BELOW,
        &res_body,
    );
    let choose_at = FrameResolve::SIZE as u16;
    let mut ch_body = [0u8; FrameChoose::SIZE - frame::HEADER];
    ch_body[offset_of!(FrameChoose, ckind) - frame::HEADER] = ck::OBJECT;
    ch_body[offset_of!(FrameChoose, dest) - frame::HEADER
        ..offset_of!(FrameChoose, dest) - frame::HEADER + 2]
        .copy_from_slice(&0u16.to_le_bytes());
    ch_body[offset_of!(FrameChoose, picked) - frame::HEADER] = 1;
    write_frame(
        &mut g,
        choose_at,
        FrameKind::Choose,
        FrameChoose::SIZE,
        0,
        0,
        &ch_body,
    );
    let nested_at = choose_at + FrameChoose::SIZE as u16;
    let mut nested_body = [0u8; FrameChoose::SIZE - frame::HEADER];
    nested_body[offset_of!(FrameChoose, ckind) - frame::HEADER] = ck::PLAYER;
    nested_body[offset_of!(FrameChoose, dest) - frame::HEADER
        ..offset_of!(FrameChoose, dest) - frame::HEADER + 2]
        .copy_from_slice(&choose_at.to_le_bytes());
    write_frame(
        &mut g,
        nested_at,
        FrameKind::Choose,
        FrameChoose::SIZE,
        0,
        choose_at,
        &nested_body,
    );

    let v = SeatView::new(Board::new(&mut *g, None), 0);
    assert_eq!(
        v.posing_context(&pending(0, Topic::Plain)),
        PosingContext {
            source_object: Some(2),
            choose_kind: u8::MAX,
            cursor: 0,
            ..PosingContext::default()
        }
    );
    assert_eq!(
        v.posing_context(&pending(choose_at, Topic::Permanent)),
        PosingContext {
            source_object: Some(2),
            choose_kind: ck::OBJECT,
            cursor: 1,
            ..PosingContext::default()
        }
    );
    assert_eq!(
        v.posing_context(&pending(nested_at, Topic::Plain)),
        PosingContext {
            source_object: Some(2),
            choose_kind: ck::PLAYER,
            cursor: 0,
            ..PosingContext::default()
        }
    );

    // 4. CombatDamage frame (attacker at combatant row 1 -> slot 1 -> pos 1)
    //    and Choose(DAMAGE) pointing to CombatDamage.
    g.combatants[0].obj = ref0;
    g.combatants[0].flags = combat_role::ATTACKER;
    g.combatants[1].obj = ref1;
    g.combatants[1].flags = combat_role::ATTACKER;
    g.combat[combat_at::N_COMBATANTS..combat_at::N_COMBATANTS + 2]
        .copy_from_slice(&2u16.to_le_bytes());

    let mut dmg_body = [0u8; FrameDamage::SIZE - frame::HEADER];
    dmg_body[offset_of!(FrameDamage, cursor) - frame::HEADER
        ..offset_of!(FrameDamage, cursor) - frame::HEADER + 2]
        .copy_from_slice(&1u16.to_le_bytes());
    write_frame(
        &mut g,
        0,
        FrameKind::CombatDamage,
        FrameDamage::SIZE,
        0,
        frame::NONE_BELOW,
        &dmg_body,
    );
    let ch_dmg_at = FrameDamage::SIZE as u16;
    let mut ch_dmg_body = [0u8; FrameChoose::SIZE - frame::HEADER];
    ch_dmg_body[offset_of!(FrameChoose, ckind) - frame::HEADER] = ck::DAMAGE;
    ch_dmg_body[offset_of!(FrameChoose, dest) - frame::HEADER
        ..offset_of!(FrameChoose, dest) - frame::HEADER + 2]
        .copy_from_slice(&0u16.to_le_bytes());
    write_frame(
        &mut g,
        ch_dmg_at,
        FrameKind::Choose,
        FrameChoose::SIZE,
        0,
        0,
        &ch_dmg_body,
    );

    let v = SeatView::new(Board::new(&mut *g, None), 0);
    assert_eq!(
        v.posing_context(&pending(0, Topic::Plain)),
        PosingContext {
            source_object: Some(1),
            choose_kind: u8::MAX,
            cursor: 1,
            ..PosingContext::default()
        }
    );
    assert_eq!(
        v.posing_context(&pending(ch_dmg_at, Topic::Plain)),
        PosingContext {
            source_object: Some(1),
            choose_kind: ck::DAMAGE,
            cursor: 1,
            ..PosingContext::default()
        }
    );

    // 5. TriggerOrder targeting stage (top of stack is slot 2 -> pos 2, target index 3).
    write_frame(
        &mut g,
        0,
        FrameKind::TriggerOrder,
        frame::HEADER,
        0x103,
        frame::NONE_BELOW,
        &[],
    );
    let v = SeatView::new(Board::new(&mut *g, None), 0);
    assert_eq!(
        v.posing_context(&pending(0, Topic::Target)),
        PosingContext {
            source_object: Some(2),
            choose_kind: u8::MAX,
            cursor: 3,
            ..PosingContext::default()
        }
    );
}

#[test]
fn posing_context_never_panics_on_any_frame_kind_or_bad_offset() {
    let mut g = Box::new(St::EMPTY);

    // Every FrameKind at minimal header-only size (8 bytes) must not panic.
    for kind in FrameKind::ALL {
        write_frame(&mut g, 0, kind, frame::HEADER, 0, frame::NONE_BELOW, &[]);
        let v = SeatView::new(Board::new(&mut *g, None), 0);
        let ctx = v.posing_context(&pending(0, Topic::Plain));
        assert_eq!(ctx.source_object, None, "minimal {kind:?}");
        assert_eq!(ctx.choose_kind, u8::MAX, "minimal {kind:?}");
    }

    // Out-of-bounds offset and self-referential Choose frame must not panic or loop.
    let mut self_ch = [0u8; FrameChoose::SIZE - frame::HEADER];
    self_ch[offset_of!(FrameChoose, ckind) - frame::HEADER] = ck::HAND;
    self_ch[offset_of!(FrameChoose, dest) - frame::HEADER
        ..offset_of!(FrameChoose, dest) - frame::HEADER + 2]
        .copy_from_slice(&0u16.to_le_bytes());
    write_frame(
        &mut g,
        0,
        FrameKind::Choose,
        FrameChoose::SIZE,
        0,
        0,
        &self_ch,
    );
    let v = SeatView::new(Board::new(&mut *g, None), 0);
    assert_eq!(
        v.posing_context(&pending(0, Topic::Hand)),
        PosingContext {
            source_object: None,
            choose_kind: ck::HAND,
            cursor: 0,
            ..PosingContext::default()
        }
    );
    assert_eq!(
        v.posing_context(&pending(9999, Topic::Plain)),
        PosingContext {
            source_object: None,
            choose_kind: u8::MAX,
            cursor: 0,
            ..PosingContext::default()
        }
    );
}

#[test]
fn all_extra_methods_are_zero_alloc() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let bf = zone::battlefield(N);

    create(&mut g, &mut d, 0, bf, 0, LEGEND_CREATURE);
    create(&mut g, &mut d, 1, zone::hand(1), 1, 201);
    create(&mut g, &mut d, 2, zone::library(0), 0, 301);
    g.slots[1].known |= 1 << 0;
    g.slots[2].known |= 1 << 0;

    let o0 = g.obj(0).expect("live").to_u32();
    for kind in 1..=5u32 {
        em(
            &mut g,
            &mut d,
            Event::new(K::AddCounters, 0)
                .with_seat(SEAT_NONE)
                .with_a(o0)
                .with_c(kind | (2 << 8)),
        );
    }

    let mut res_body = [0u8; FrameResolve::SIZE - frame::HEADER];
    res_body[offset_of!(FrameResolve, obj) - frame::HEADER
        ..offset_of!(FrameResolve, obj) - frame::HEADER + 4]
        .copy_from_slice(&o0.to_le_bytes());
    write_frame(
        &mut g,
        0,
        FrameKind::Resolve,
        FrameResolve::SIZE,
        0,
        frame::NONE_BELOW,
        &res_body,
    );

    *d = Dv::ZERO;
    chars::pull(&*g, &mut *d, &TestProg, &mut *x).expect("chars");

    let p = pending(0, Topic::Plain);
    let _guard = gx_alloc::check::arm();
    let v = SeatView::new(Board::new(&mut *g, Some(d.view())), 0);
    let ex = v.object_extra(0).expect("extra");
    assert_eq!(ex.supertypes, ty::LEGENDARY);
    let mut spill_count = 0usize;
    v.spill_counters(0, |_, _| spill_count += 1);
    assert_eq!(spill_count, 2);
    let ctx = v.posing_context(&p);
    assert_eq!(ctx.source_object, Some(0));
    let _hist = v.turn_history(0);
    let mut rev_count = 0usize;
    v.revealed_hand_objects(1, |_| rev_count += 1);
    assert_eq!(rev_count, 1);
    let mut lib_count = 0usize;
    v.known_library_objects(0, |_, _| lib_count += 1);
    assert_eq!(lib_count, 1);
}
