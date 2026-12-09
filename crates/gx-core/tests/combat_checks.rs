//! Combat requirement solver and attack/block cost payment (CR 508.1a, 508.1d,
//! 508.1g-508.1j, 509.1a, 509.1c-509.1f, 702.111b, 734.1, 800.4a;
//! docs/hld/10-combat.md).
//!
//! Four seats; every engine call runs armed with zero allocations.

gx_alloc::install!();

mod combat_support;
use combat_support::*;
use gx_core::control::Topic;
use gx_core::control::combat::TARGET_OBJ;

/// CR 509.1c, 702.111b: a non-required menace attacker and a required plain
/// attacker with two blockers. Blocking the menace attacker first would lock
/// up both blockers and drop the plain attacker's requirement, so blocking the
/// menace attacker is not offered.
#[test]
fn menace_attacker_not_offered_when_it_would_break_another_block_requirement() {
    let mut w = W::new(11);
    let a = w.active();
    let def = next_seat(a);
    let men = w.create(MENACE_PLAIN, a);
    let req = w.create(MUST_PLAIN, a);
    let b1 = w.create(BEAR, def);
    let b2 = w.create(BEAR, def);
    let o = w.declare_attackers(&[(men, def), (req, def)]);
    let Outcome::Decision(d) = w.until(o, |_, d| d.kind == DecisionKind::DeclareBlockers) else {
        panic!("expected declare blockers");
    };
    let codes = w.codes(&d);
    assert!(!codes.contains(&code(class::DONE, 0)));
    assert!(codes.contains(&w.block_code(b1, req)));
    assert!(codes.contains(&w.block_code(b2, req)));
    assert!(!codes.contains(&w.block_code(b1, men)));
    assert!(!codes.contains(&w.block_code(b2, men)));
}

/// CR 509.1c: two lure attackers and one blocker able to block both: either
/// block is legal, declaring none is not.
#[test]
fn two_lure_attackers_allow_either_block_but_not_done() {
    let mut w = W::new(12);
    let a = w.active();
    let def = next_seat(a);
    let l1 = w.create(LURE_BEAST, a);
    let l2 = w.create(LURE_BEAST, a);
    let b = w.create(BEAR, def);
    let o = w.declare_attackers(&[(l1, def), (l2, def)]);
    let Outcome::Decision(d) = w.until(o, |_, d| d.kind == DecisionKind::DeclareBlockers) else {
        panic!("expected declare blockers");
    };
    let codes = w.codes(&d);
    assert!(!codes.contains(&code(class::DONE, 0)));
    assert!(codes.contains(&w.block_code(b, l1)));
    assert!(codes.contains(&w.block_code(b, l2)));
}

/// CR 509.1c, 613.11: a blocker under another requirement (`BlockRequire`)
/// facing a lure-rule-bit attacker and a plain attacker must block the lure
/// attacker to obey the maximum (2 requirements vs 1).
#[test]
fn lure_rule_bit_combines_with_block_require_maximum() {
    let mut w = W::new(19);
    let a = w.active();
    let def = next_seat(a);
    let lured = w.create(RULE_LURE, a);
    let plain = w.create(BEAR, a);
    let guard = w.create(DUTY_GUARD, def);
    let o = w.declare_attackers(&[(lured, def), (plain, def)]);
    let Outcome::Decision(d) = w.until(o, |_, d| d.kind == DecisionKind::DeclareBlockers) else {
        panic!("expected declare blockers");
    };
    let codes = w.codes(&d);
    assert!(!codes.contains(&code(class::DONE, 0)));
    assert!(codes.contains(&w.block_code(guard, lured)));
    assert!(!codes.contains(&w.block_code(guard, plain)));
}

/// CR 508.1a, 508.1h-508.1j, 734.1: when an attack cost cannot be paid in the
/// 508.1i mana window (the player taps a source for {R}, paying 1 life for
/// it, instead of {W}), payment fails and rolls back to the 508.1a undo mark:
/// the attacker is untapped and out of combat, the source is untapped, the
/// mana pool is empty and the life is back.
#[test]
fn unpayable_attack_cost_rolls_back_to_508_1a_undo_mark() {
    let mut w = W::new(13);
    let a = w.active();
    let def = next_seat(a);
    let boar = w.create(TOLL_BOAR_W, a);
    let pain = w.create(PAIN_WR, a);
    let life = w.g.seats[usize::from(a)].life;

    let d = w.to(DecisionKind::DeclareAttackers);
    assert!(w.codes(&d).contains(&W::attack_code(boar, u32::from(def))));
    // Declare boar -> last attacker -> taps -> locks {W} -> opens 508.1i mana window.
    let Outcome::Decision(d) = w.pick(&d, W::attack_code(boar, u32::from(def))) else {
        panic!("expected mana window");
    };
    assert_eq!(d.kind, DecisionKind::Choose);
    assert_eq!(d.topic, Topic::Mana);
    // Tap the source for {R} (ability 1) instead of {W} (ability 0): cannot pay {W}!
    // No mana abilities remain, so the frame goes to PAY, fails, and rolls back to 508.1a!
    let red_code = code(
        class::MANA,
        gx_core::control::activate::operand(pain.slot, 1),
    );
    let Outcome::Decision(after) = w.pick(&d, red_code) else {
        panic!("expected DeclareAttackers after rollback");
    };
    assert_eq!(after.kind, DecisionKind::DeclareAttackers);
    assert_eq!(w.g.slots[boar.slot as usize].status & status::TAPPED, 0);
    assert_eq!(w.g.slots[boar.slot as usize].status & status::ATTACKING, 0);
    assert_eq!(w.g.slots[pain.slot as usize].status & status::TAPPED, 0);
    assert_eq!(gx_core::mana::pool(&mut *w.g, a), [0; emana::CELLS]);
    assert_eq!(w.g.seats[usize::from(a)].life, life, "the life is back");
}

/// CR 509.1a, 509.1d-509.1f, 734.1: when a block cost cannot be paid in the
/// 509.1e mana window, payment fails and rolls back that defending seat's
/// declaration to its 509.1a undo mark.
#[test]
fn unpayable_block_cost_rolls_back_to_509_1a_undo_mark() {
    let mut w = W::new(14);
    let a = w.active();
    let def = next_seat(a);
    let atk = w.create(BEAR, a);
    let guard = w.create(TOLL_GUARD_W, def);
    let pain = w.create(PAIN_WR, def);
    let life = w.g.seats[usize::from(def)].life;

    let o = w.declare_attackers(&[(atk, def)]);
    let Outcome::Decision(d) = w.until(o, |_, d| d.kind == DecisionKind::DeclareBlockers) else {
        panic!("expected declare blockers");
    };
    let blk = w.block_code(guard, atk);
    let Outcome::Decision(d) = w.pick(&d, blk) else {
        panic!("expected mana window");
    };
    assert_eq!(d.kind, DecisionKind::Choose);
    assert_eq!(d.topic, Topic::Mana);
    let red_code = code(
        class::MANA,
        gx_core::control::activate::operand(pain.slot, 1),
    );
    let Outcome::Decision(after) = w.pick(&d, red_code) else {
        panic!("expected DeclareBlockers after rollback");
    };
    assert_eq!(after.kind, DecisionKind::DeclareBlockers);
    assert_eq!(w.g.slots[guard.slot as usize].status & status::BLOCKING, 0);
    assert_eq!(w.g.slots[pain.slot as usize].status & status::TAPPED, 0);
    assert_eq!(gx_core::mana::pool(&mut *w.g, def), [0; emana::CELLS]);
    assert_eq!(w.g.seats[usize::from(def)].life, life, "the life is back");
}

/// CR 508.1i, 509.1e, 605.3a: a `{W}` cost and a source with one cost-free
/// ability per colour. Tapped for {R} the source could not pay, and nothing
/// else can, so neither window lists the red ability: the white one alone.
#[test]
fn a_combat_cost_window_omits_the_colour_that_cannot_pay() {
    let white = |dual: ObjRef| {
        code(
            class::MANA,
            gx_core::control::activate::operand(dual.slot, 0),
        )
    };
    // The attack cost.
    let mut w = W::new(13);
    let a = w.active();
    let def = next_seat(a);
    let boar = w.create(TOLL_BOAR_W, a);
    let dual = w.create(DUAL_WR, a);
    let d = w.to(DecisionKind::DeclareAttackers);
    let Outcome::Decision(d) = w.pick(&d, W::attack_code(boar, u32::from(def))) else {
        panic!("expected mana window");
    };
    assert_eq!((d.kind, d.topic), (DecisionKind::Choose, Topic::Mana));
    assert_eq!(w.codes(&d), [white(dual)]);

    // The block cost.
    let mut w = W::new(14);
    let a = w.active();
    let def = next_seat(a);
    let atk = w.create(BEAR, a);
    let guard = w.create(TOLL_GUARD_W, def);
    let dual = w.create(DUAL_WR, def);
    let o = w.declare_attackers(&[(atk, def)]);
    let Outcome::Decision(d) = w.until(o, |_, d| d.kind == DecisionKind::DeclareBlockers) else {
        panic!("expected declare blockers");
    };
    let blk = w.block_code(guard, atk);
    let Outcome::Decision(d) = w.pick(&d, blk) else {
        panic!("expected mana window");
    };
    assert_eq!((d.kind, d.topic), (DecisionKind::Choose, Topic::Mana));
    assert_eq!(w.codes(&d), [white(dual)]);
}

/// CR 508.1d, 508.1h: a player is never required to pay an attack cost to
/// satisfy a requirement ("attacks each combat if able"). With a per-defender
/// tax on one opponent and a free opponent elsewhere, DONE is withheld, the
/// free opponent is offered, and the taxed opponent is also offered when
/// affordable.
#[test]
fn attack_cost_never_forces_payment_for_requirement() {
    // All targets taxed (self attack-cost {1}) even with mana available: DONE is offered.
    let mut w = W::new(15);
    let a = w.active();
    let def = next_seat(a);
    let boar = w.create(TOLL_MUST_ATK, a);
    w.create(SPRING_G, a);
    let d = w.to(DecisionKind::DeclareAttackers);
    let codes = w.codes(&d);
    assert!(codes.contains(&code(class::DONE, 0)));
    assert!(codes.contains(&W::attack_code(boar, u32::from(def))));

    // One defender taxed ({2}), others free: DONE is not offered; taxed defender
    // is offered only when affordable.
    let mut w = W::new(16);
    let a = w.active();
    let taxed = next_seat(a);
    let free = (a + 2) % 4;
    let boar = w.create(MUST_BOAR, a);
    w.create(TAX_WARD, taxed);
    let d = w.to(DecisionKind::DeclareAttackers);
    let codes = w.codes(&d);
    assert!(!codes.contains(&code(class::DONE, 0)));
    assert!(codes.contains(&W::attack_code(boar, u32::from(free))));
    assert!(!codes.contains(&W::attack_code(boar, u32::from(taxed))));
    let _ = TARGET_OBJ;
}

/// CR 509.1c, 509.1d: a player is never required to pay a block cost to
/// satisfy a block requirement, even when mana is available.
#[test]
fn block_cost_never_forces_payment_for_requirement() {
    let mut w = W::new(17);
    let a = w.active();
    let def = next_seat(a);
    let atk = w.create(BEAR, a);
    let guard = w.create(TOLL_MUST_BLK, def);
    w.create(SPRING_G, def);
    let o = w.declare_attackers(&[(atk, def)]);
    let Outcome::Decision(d) = w.until(o, |_, d| d.kind == DecisionKind::DeclareBlockers) else {
        panic!("expected declare blockers");
    };
    let codes = w.codes(&d);
    assert!(codes.contains(&code(class::DONE, 0)));
    assert!(codes.contains(&w.block_code(guard, atk)));
}

/// CR 508.1a, 800.4a, 734.1 (#433): while the attacking seat pays an
/// attack cost (its 508.1a undo mark open), a defending seat's concession
/// waits: nothing is rolled back and nothing written. The attacking seat's
/// own concession rolls its open mark back first, then it leaves.
#[test]
fn a_concession_during_an_open_attack_mark_rolls_back_only_the_leavers() {
    let mut w = W::new(18);
    let a = w.active();
    let def = next_seat(a);
    let boar = w.create(TOLL_BOAR_W, a);
    w.create(DUAL_WR, a);
    let d = w.to(DecisionKind::DeclareAttackers);
    let Outcome::Decision(win) = w.pick(&d, W::attack_code(boar, u32::from(def))) else {
        panic!("expected the 508.1i mana window");
    };
    assert_eq!(win.topic, Topic::Mana, "the attacker's mark is open");
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &w.book, &mut *w.x);
    let mut log = ();
    let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut w.g, &mut w.d, &mut log, &mut env);
    assert_eq!(game::leave(&mut cx, 1u8 << def), Ok(false), "it waits");
    assert_eq!(game::blocked(&mut cx, 1u8 << def), Ok(true));
    assert_eq!(cx.live_mask() & 1 << def, 1 << def, "the defender is in");
    assert_eq!(game::leave(&mut cx, 1u8 << a), Ok(true), "its own mark");
    assert_eq!(cx.live_mask() & 1 << a, 0, "the attacker left");
    let o = w.step();
    assert!(matches!(o, Outcome::Decision(_)));
}

/// CR 611.3a, 110.5, 508.1g: an attack tax gated on its source being untapped
/// is collected only while that source is untapped. The taxed seat costs {1}
/// while its warden is untapped and is free once the warden taps.
#[test]
fn an_attack_tax_gated_on_its_source_being_untapped() {
    let mut w = W::new(19);
    let a = w.active();
    let taxed = next_seat(a);
    let raider = w.create(BEAR, a);
    let ward = w.create(GATE_WARD, taxed);
    let d = w.to(DecisionKind::DeclareAttackers);
    let attack_taxed = W::attack_code(raider, u32::from(taxed));
    assert!(!w.codes(&d).contains(&attack_taxed), "untapped: taxed");
    w.g.slots[usize::from(ward.slot)].status |= status::TAPPED;
    assert!(w.codes(&d).contains(&attack_taxed), "tapped: free");
}

/// CR 611.3a, 506.4, 509.1d: a block tax gated on its source being an
/// attacking creature is collected only while that source attacks. While it
/// attacks, a seat with no mana is offered no block; once it stays home, the
/// same block is free.
#[test]
fn a_block_tax_gated_on_its_source_attacking() {
    // The taxing creature attacks: the block is taxed, and choosing it opens
    // the 509.1e mana window (CR 509.1d-509.1e).
    let mut w = W::new(20);
    let a = w.active();
    let def = next_seat(a);
    let warden = w.create(GATE_GUARD, a);
    let raider = w.create(BEAR, a);
    let guard = w.create(BEAR, def);
    w.create(SPRING_G, def);
    let o = w.declare_attackers(&[(warden, def), (raider, def)]);
    let Outcome::Decision(d) = w.until(o, |_, d| d.kind == DecisionKind::DeclareBlockers) else {
        panic!("expected declare blockers");
    };
    let taxed = w.block_code(guard, raider);
    assert!(w.codes(&d).contains(&taxed), "attacking: taxed");
    let Outcome::Decision(d) = w.pick(&d, taxed) else {
        panic!("expected the 509.1e mana window");
    };
    assert_eq!(d.kind, DecisionKind::Choose);
    assert_eq!(d.topic, Topic::Mana);

    // The taxing creature stays home: the same block costs nothing and no
    // mana window opens.
    let mut w = W::new(21);
    let a = w.active();
    let def = next_seat(a);
    w.create(GATE_GUARD, a);
    let raider = w.create(BEAR, a);
    let guard = w.create(BEAR, def);
    let o = w.declare_attackers(&[(raider, def)]);
    let Outcome::Decision(d) = w.until(o, |_, d| d.kind == DecisionKind::DeclareBlockers) else {
        panic!("expected declare blockers");
    };
    let free = w.block_code(guard, raider);
    assert!(w.codes(&d).contains(&free), "home: free");
    let o = w.pick(&d, free);
    assert!(
        !matches!(&o, Outcome::Decision(d) if d.topic == Topic::Mana),
        "no mana window for a free block"
    );
    assert_ne!(
        w.g.slots[usize::from(guard.slot)].status & status::BLOCKING,
        0
    );
}
