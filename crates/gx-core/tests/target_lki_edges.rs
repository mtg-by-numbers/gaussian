//! Edge-case tests for target LKI, kicked multi-target spells with illegal
//! targets, dead-register propagation, damage source guards, countered stack
//! abilities, self-exiling spells, and reused stack copy slots (#1425 items
//! 1-3, #1458 item 18, #1460 item 38; CR 120.1, 120.2, 608.2b, 608.2h, 701.6a,
//! 113.7, 400.7).
//!
//! Every engine run is armed: zero allocations.

gx_alloc::install!();

mod target_lki_support;

use gx_core::act;
use gx_core::control::DecisionKind;
use gx_core::exec::ExecError;
use gx_core::legal::operand::OBJECT_BASE;
use gx_prog::filter::prop;
use gx_prog::op::Opcode;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::Full;
use gx_state::store::d01_store_identity_zones::Lki;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::PullCx;
use target_lki_support::{
    ACTIVATOR, BEAR, Book, Log, OBJECT_AND_PLAYER, ONE_OBJECT, ONE_STACK, SPELL_A, SPELL_B, St,
    World, decision,
};

/// #1425 item 1 (CR 608.2b): a kicked multi-target spell whose target 0 became
/// illegal before resolution keeps copied register `r2` dead instead of
/// fabricating `ChEntry::ZERO` (`Seat(0)` / `0`) from free `r.lki[0]`.
#[test]
fn kicked_spell_with_illegal_target_keeps_copied_register_dead() {
    let text_ctl = format!(
        "LOAD r2, r0\nDESTROY r0\nGET r3, r2, #{}\nLOSE_LIFE r3, #3\nGAIN_LIFE r1, #2\nRET",
        prop::CONTROLLER
    );
    let mut w = World::new(Book::new(&text_ctl, &OBJECT_AND_PLAYER, true), 40);
    let armed = gx_alloc::check::arm();
    let p = w.cast_kicked_with_exiled_bear();
    let top = w.stack_top();
    assert_eq!(w.g.slots[usize::from(top.slot)].stack_source, 0);
    assert_eq!(w.g.slots[usize::from(top.slot)].cast_flags & 1, 1);

    let _ = w.resolve(p);
    assert_eq!(w.life(1), 42, "Seat 1 gains 2 from legal target 1");
    assert_eq!(
        w.life(0),
        40,
        "Seat 0 must not lose 3 life from fabricated ChEntry::ZERO controller"
    );
    assert_eq!(armed.disarm(), 0);
}

/// #1458 item 18 (CR 608.2b): deadness from an illegal target propagates
/// through `MUL`, `ADD`, and comparisons so downstream ops do not see live `0`.
#[test]
fn illegal_target_dead_propagates_through_mul_add_and_cmp() {
    let text = format!(
        "LOAD r2, r0\nGET r3, r2, #{}\nMUL r4, r3, #2\nADD r5, r4, #1\nLOSE_LIFE r1, r5\nRET",
        prop::POWER
    );
    let mut w = World::new(Book::new(&text, &OBJECT_AND_PLAYER, true), 40);
    let armed = gx_alloc::check::arm();
    let p = w.cast_kicked_with_exiled_bear();
    let _ = w.resolve(p);
    assert_eq!(
        w.life(1),
        40,
        "Seat 1 life must be unchanged (dead r3 -> dead r4 -> dead r5, not live 1)"
    );
    let regs = w
        .exec_direct(&text, [0, 1, 0, 0, 0, 0, 0, 0], 1 << 0)
        .expect("direct exec succeeds");
    assert_ne!(
        regs.dead & (1 << 4),
        0,
        "r4 must be dead after MUL on dead r3"
    );
    assert_ne!(
        regs.dead & (1 << 5),
        0,
        "r5 must be dead after ADD on dead r4"
    );
    assert_eq!(
        w.life(1),
        40,
        "Seat 1 life still unchanged after direct exec"
    );
    assert_eq!(armed.disarm(), 0);
}

/// #1458 item 18 (CR 608.2b): `EQ`, `COUNT_COUNTERS`, and `GET_TALLY` kill
/// their destination register when given a dead input instead of leaving live `0`.
#[test]
fn illegal_target_dead_propagates_through_eq_count_counters_and_get_tally() {
    // EQ on dead r3 kills r4 so neither a follow-up `EQ r5, r4, #0` nor a prior
    // live `1` in r4 can make `JUMP_IF` fire.
    let text_eq = format!(
        "LOAD r2, r0\nGET r3, r2, #{}\nEQ r4, r3, #0\nEQ r5, r4, #0\nJUMP_IF r5, #6\nRET\nLOSE_LIFE r1, #3\nRET",
        prop::POWER
    );
    let mut w = World::new(Book::new(&text_eq, &OBJECT_AND_PLAYER, true), 40);
    let armed = gx_alloc::check::arm();
    let p = w.cast_kicked_with_exiled_bear();
    let _ = w.resolve(p);
    assert_eq!(
        w.life(1),
        40,
        "EQ on dead r3 must kill r4 and not trigger JUMP_IF"
    );
    let r_eq = w
        .exec_direct(&text_eq, [0, 1, 0, 0, 1, 0, 0, 0], 1 << 0)
        .unwrap();
    assert_ne!(
        r_eq.dead & (1 << 4),
        0,
        "r4 must be dead after EQ on dead r3"
    );
    assert_ne!(
        r_eq.dead & (1 << 5),
        0,
        "r5 must be dead after EQ on dead r4"
    );

    // COUNT_COUNTERS on dead r0 kills r4 so ADD + LOSE_LIFE does nothing.
    assert_eq!(armed.disarm(), 0);
    let text_cc = "COUNT_COUNTERS r4, r0, #1\nADD r5, r4, #1\nLOSE_LIFE r1, r5\nRET";
    let mut w2 = World::new(Book::new(text_cc, &OBJECT_AND_PLAYER, true), 40);
    let armed2 = gx_alloc::check::arm();
    let p2 = w2.cast_kicked_with_exiled_bear();
    let _ = w2.resolve(p2);
    assert_eq!(w2.life(1), 40, "COUNT_COUNTERS on dead r0 must kill r4");
    let r_cc = w2
        .exec_direct(text_cc, [0, 1, 0, 0, 0, 0, 0, 0], 1 << 0)
        .unwrap();
    assert_ne!(
        r_cc.dead & (1 << 4),
        0,
        "r4 must be dead after COUNT_COUNTERS"
    );
    assert_eq!(armed2.disarm(), 0);

    // GET_TALLY on dead r0 kills r4 so ADD + LOSE_LIFE does nothing.
    let text_gt = "GET_TALLY r4, r0, #0\nADD r5, r4, #1\nLOSE_LIFE r1, r5\nRET";
    let mut w3 = World::new(Book::new(text_gt, &OBJECT_AND_PLAYER, true), 40);
    let armed3 = gx_alloc::check::arm();
    let p3 = w3.cast_kicked_with_exiled_bear();
    let _ = w3.resolve(p3);
    assert_eq!(w3.life(1), 40, "GET_TALLY on dead r0 must kill r4");
    let r_gt = w3
        .exec_direct(text_gt, [0, 1, 0, 0, 0, 0, 0, 0], 1 << 0)
        .unwrap();
    assert_ne!(r_gt.dead & (1 << 4), 0, "r4 must be dead after GET_TALLY");
    assert_eq!(armed3.disarm(), 0);
}

/// #1460 item 38 (CR 120.1, 120.2): only objects can be the source of damage,
/// never a player seat; `DEAL_DAMAGE` rejects a seat source with `Operand`.
#[test]
fn deal_damage_rejects_seat_as_source() {
    let mut w = World::new(Book::new("RET", &ONE_OBJECT, false), 40);
    let armed = gx_alloc::check::arm();
    let bear = w.put_bf(BEAR, 1);
    let text = "DEAL_DAMAGE ctx.controller, r0, #2\nRET";
    for to in [bear.to_u32(), 1u32] {
        let err = w.exec_direct(text, [to, 0, 0, 0, 0, 0, 0, 0], 0);
        assert_eq!(
            err,
            Err(ExecError::Operand {
                pc: 0,
                op: Opcode::DealDamage,
            }),
            "seat source must be rejected for recipient {to}"
        );
    }
    assert_eq!(armed.disarm(), 0);
}

/// #1425 item 2 (CR 608.2h, 701.6a, 113.7): countering a stack ability target
/// (`EventKind::PopStack`) captures `TargetLki`, so a follow-up `GET #CONTROLLER`
/// reads the countered ability's controller.
#[test]
fn countering_stack_ability_target_captures_target_lki() {
    let text = format!(
        "LOAD r1, r0\nCOUNTER r0\nGET r2, r1, #{}\nLOSE_LIFE r2, #3\nRET",
        prop::CONTROLLER
    );
    let mut w = World::new(Book::new(&text, &ONE_STACK, false), 40);
    let armed = gx_alloc::check::arm();
    let act_perm = w.put_bf(ACTIVATOR, 1);
    let counter_card = w.put_in(SPELL_A, 0, zone::hand(0));

    // Seat 1 activates the ability.
    let d1 = w.until_priority(1);
    let act_i = w.find_activate(&d1, act_perm);
    let after_act = decision(w.apply(&d1, act_i));
    let ab = w.stack_top();
    assert_ne!(w.g.slots[usize::from(ab.slot)].stack_source, 0);

    // Seat 0 responds by casting the counterspell targeting the stack ability.
    let d0 = w.pass_until_priority(after_act, 0);
    let cast_i = w.find_cast(&d0, counter_card);
    let t0 = decision(w.apply(&d0, cast_i));
    let i0 = w.choose(&t0, OBJECT_BASE + u32::from(ab.slot));
    let p = decision(w.apply(&t0, i0));
    let _ = w.resolve(p);

    assert_eq!(w.log.pop_counter_count, 1, "ability countered via PopStack");
    assert_eq!(
        w.life(1),
        37,
        "Seat 1 loses 3 life (ability did not resolve and TargetLki captured controller 1)"
    );
    assert_eq!(armed.disarm(), 0);
}

/// #1425 item 3a (CR 608.2h, 400.7): a resolving spell that exiles `ctx.self`
/// first still captures `TargetLki` when it subsequently destroys target 0.
#[test]
fn self_exiling_resolving_spell_still_captures_target_lki() {
    let text = format!(
        "LOAD r1, r0\nEXILE ctx.self\nDESTROY r0\nGET r2, r1, #{}\nLOSE_LIFE r2, #2\nRET",
        prop::CONTROLLER
    );
    let mut w = World::new(Book::new(&text, &ONE_OBJECT, false), 40);
    let armed = gx_alloc::check::arm();
    let bear = w.put_bf(BEAR, 1);
    let spell_card = w.put_in(SPELL_A, 0, zone::hand(0));

    let d0 = w.until_priority(0);
    let cast_i = w.find_cast(&d0, spell_card);
    let t0 = decision(w.apply(&d0, cast_i));
    let i0 = w.choose(&t0, OBJECT_BASE + u32::from(bear.slot));
    let p = decision(w.apply(&t0, i0));
    let _ = w.resolve(p);

    assert_eq!(w.zone_of(bear), zone::graveyard(1), "target destroyed");
    assert_eq!(w.zone_of(spell_card), zone::exile(4), "spell exiled itself");
    assert_eq!(
        w.life(1),
        38,
        "Seat 1 loses 2 life via TargetLki even after the resolving spell exiled itself"
    );
    assert_eq!(armed.disarm(), 0);
}

/// #1425 item 3b (CR 608.2h, 400.7): when a resolving stack copy leaves the
/// stack and frees its slot while its `Resolve` frame remains active, a second
/// targeted spell reusing that exact slot index must never leak its target into
/// the outer `Resolve` frame's LKI tail.
#[test]
fn reused_stack_copy_slot_does_not_leak_new_spell_targets_into_outer_tail() {
    // Spell A suspends immediately on CHOOSE_MAY so its Resolve frame stays live.
    let book = Book::new("CHOOSE_MAY r1, ctx.controller\nRET", &ONE_OBJECT, false)
        .with_spell_b("RET", &ONE_OBJECT);
    let mut w = World::new(book, 40);
    let armed = gx_alloc::check::arm();
    let bear_outer = w.put_bf(BEAR, 1);
    let bear_other = w.put_bf(BEAR, 2);
    let card_b = w.put_in(SPELL_B, 0, zone::hand(0));
    let card_a = w.put_in(SPELL_A, 0, zone::hand(0));

    // Cast Spell B targeting bear_other (stays on stack).
    let d0 = w.until_priority(0);
    let cast_b = w.find_cast(&d0, card_b);
    let tb = decision(w.apply(&d0, cast_b));
    let ib = w.choose(&tb, OBJECT_BASE + u32::from(bear_other.slot));
    let after_b = decision(w.apply(&tb, ib));
    let spell_b_stack = w.stack_top();

    // Cast Spell A targeting bear_outer on top of Spell B.
    let cast_a = w.find_cast(&after_b, card_a);
    let ta = decision(w.apply(&after_b, cast_a));
    let ia = w.choose(&ta, OBJECT_BASE + u32::from(bear_outer.slot));
    let after_a = decision(w.apply(&ta, ia));
    let spell_a_stack = w.stack_top();

    // Create a stack copy of Spell A at a free slot, above Spell A.
    let copy_slot = (0..w.g.slots.len())
        .find(|&i| zone::bit(&w.g.free, i))
        .expect("free slot") as u16;
    let copy_outer = w.with(|cx| {
        let b = cx.batch().unwrap();
        let ev = Event::new(K::CopyStack, b)
            .with_seat(0)
            .with_a(u32::from(copy_slot))
            .with_b(spell_a_stack.to_u32());
        cx.emit_with(&ev, &[]).unwrap()
    });
    assert_eq!(copy_outer.slot, copy_slot);

    // Pass all 4 seats so copy_outer starts resolving and suspends at CHOOSE_MAY.
    let mut d = after_a;
    for _ in 0..8 {
        if d.kind == DecisionKind::Choose {
            break;
        }
        d = decision(w.apply(&d, 0));
    }
    assert_eq!(
        d.kind,
        DecisionKind::Choose,
        "outer Resolve frame suspended"
    );

    let tail =
        w.g.regions()
            .target_lki_tail()
            .expect("outer Resolve frame has target LKI tail");
    assert_eq!(tail.obj, copy_outer.to_u32());
    assert_eq!(tail.n, 1);

    // Outer stack copy leaves the stack (Cause::Cease frees `copy_slot`).
    w.with(|cx| {
        let b = cx.batch().unwrap();
        let ev = Event::zone_move(
            b,
            copy_outer.to_u32(),
            pack_dest(zone::NONE, Pos::Top),
            Cause::Cease,
        );
        cx.emit_with(&ev, &[]).unwrap();
    });
    assert!(zone::bit(&w.g.free, usize::from(copy_slot)));

    // A second targeted spell copy (of Spell B, targeting bear_other) reuses `copy_slot`.
    let copy_new = w.with(|cx| {
        let b = cx.batch().unwrap();
        let ev = Event::new(K::CopyStack, b)
            .with_seat(0)
            .with_a(u32::from(copy_slot))
            .with_b(spell_b_stack.to_u32());
        cx.emit_with(&ev, &[]).unwrap()
    });
    assert_eq!(copy_new.slot, copy_slot);
    assert_ne!(copy_new.incarnation, copy_outer.incarnation);

    // Now move bear_other (the new spell's target, NOT the outer frame's target).
    let move_ev = Event::zone_move(
        0,
        bear_other.to_u32(),
        pack_dest(zone::exile(2), Pos::Top),
        Cause::Effect,
    );
    let mut pcx = PullCx::new(&w.book, &mut *w.x);
    act::act::<Full, Log, St>(
        &mut *w.g,
        &mut *w.d,
        &mut w.log,
        &mut pcx,
        &[move_ev],
        &[],
        &[],
    )
    .expect("exile bear_other");

    // Outer Resolve frame's LKI tail must stay all-zero (must not capture bear_other).
    let entry = &w.g.frames[tail.at..tail.at + Lki::SIZE];
    assert!(
        entry.iter().all(|&b| b == 0),
        "outer LKI tail leaked new spell's target: old={}",
        u32::from_le_bytes(entry[..4].try_into().unwrap())
    );
    assert_eq!(armed.disarm(), 0);
}
