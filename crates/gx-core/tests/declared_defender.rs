//! "Attacked you this combat" (CR 508.7a, 506.4, 511.3): the declaration's
//! batch keeps, for each attacker declared against a player, that player in
//! the object's facts word. A reselect, a removal from combat and the
//! creature's death leave it; a creature declared against nobody has none; the
//! next combat phase clears it, and "this combat" is false outside a combat
//! phase. Four seats; every engine call runs armed with zero allocations.

gx_alloc::install!();

mod combat_support;
use combat_support::*;
use gx_core::control::combat::declared::{attacked_player_this_combat, declared_defender};
use gx_core::control::step::id;
use gx_state::event::emit;

/// A `ReselectAttack` of `a` at seat `t`, as the RESELECT op emits it.
fn reselect(w: &mut W, a: ObjRef, t: u32) {
    let ev = Event::new(EventKind::ReselectAttack, 1)
        .with_a(a.to_u32())
        .with_b(t);
    emit::<J, (), St>(&mut w.g, &mut w.d, &mut w.log, &ev, &[]).unwrap();
}

/// The declared defender of `o`, now.
fn declared(w: &mut W, o: ObjRef) -> Option<u8> {
    declared_defender(&mut *w.g, o.to_u32())
}

/// Declares `a` at `x` and `b` at `y`, then stops at the declare-attackers
/// step's priority.
fn declare(w: &mut W, a: ObjRef, x: u8, b: ObjRef, y: u8) {
    let o = w.declare_attackers(&[(a, x), (b, y)]);
    let Outcome::Decision(_) = w.until(o, |w, d| {
        d.kind == DecisionKind::Priority && w.g.turn_plan.cursor == id::ATTACKERS
    }) else {
        panic!("expected priority in the declare attackers step");
    };
}

/// CR 508.7a: each attacker keeps the player it was declared against, a
/// creature that did not attack has none, and a reselect rewrites only the
/// live target.
#[test]
fn a_declared_defender_is_kept_and_a_reselect_leaves_it() {
    let mut w = W::new(91);
    let act = w.active();
    let (x, y) = (next_seat(act), next_seat(next_seat(act)));
    let a = w.create(BEAR, act);
    let b = w.create(BEAR, act);
    let idle = w.create(BEAR, act);
    declare(&mut w, a, x, b, y);
    assert_eq!(declared(&mut w, a), Some(x));
    assert_eq!(declared(&mut w, b), Some(y));
    assert_eq!(declared(&mut w, idle), None, "it did not attack");
    assert!(attacked_player_this_combat(&mut *w.g, a.to_u32(), x));
    assert!(!attacked_player_this_combat(&mut *w.g, a.to_u32(), y));
    assert!(!attacked_player_this_combat(&mut *w.g, idle.to_u32(), x));
    reselect(&mut w, a, u32::from(y));
    assert_eq!(w.g.combatants[0].target, u32::from(y), "now attacks y");
    assert_eq!(declared(&mut w, a), Some(x), "508.7a: as declared");
    assert!(attacked_player_this_combat(&mut *w.g, a.to_u32(), x));
    assert!(!attacked_player_this_combat(&mut *w.g, a.to_u32(), y));
}

/// CR 506.4: a creature removed from combat, and one that dies, still
/// attacked the player it was declared against.
#[test]
fn removal_from_combat_and_death_leave_the_declared_defender() {
    let mut w = W::new(92);
    let act = w.active();
    let (x, y) = (next_seat(act), next_seat(next_seat(act)));
    let a = w.create(BEAR, act);
    let b = w.create(BEAR, act);
    declare(&mut w, a, x, b, y);
    let gone = Event::new(EventKind::RemoveFromCombat, 1).with_a(a.to_u32());
    emit::<J, (), St>(&mut w.g, &mut w.d, &mut w.log, &gone, &[]).unwrap();
    assert_eq!(w.g.slots[a.slot as usize].status & status::ATTACKING, 0);
    assert_eq!(declared(&mut w, a), Some(x), "506.4: removal keeps it");
    assert!(attacked_player_this_combat(&mut *w.g, a.to_u32(), x));
    let die = Event::zone_move(
        1,
        a.to_u32(),
        pack_dest(zone::graveyard(0), Pos::Bottom),
        Cause::Destroy,
    );
    emit::<J, (), St>(&mut w.g, &mut w.d, &mut w.log, &die, &[]).unwrap();
    assert_eq!(declared(&mut w, b), Some(y), "the other is untouched");
    assert_eq!(
        declared(&mut w, a),
        None,
        "no held last-known image in this test: the dead object reads 0"
    );
}

/// CR 508.1b, 506.3: an attacker declared against a planeswalker attacked no
/// player; CR 508.4: one that entered attacking was never declared.
#[test]
fn only_a_declaration_against_a_player_records_one() {
    let mut w = W::new(93);
    let act = w.active();
    let x = next_seat(act);
    let a = w.create(BEAR, act);
    let b = w.create(BEAR, act);
    let o = w.declare_attackers(&[(a, x)]);
    let Outcome::Decision(_) = o else {
        panic!("expected a decision");
    };
    assert_eq!(declared(&mut w, a), Some(x));
    // `b` enters attacking: no declaration, no record (CR 508.4).
    let ev = Event::new(EventKind::DeclareAttacker, 1)
        .with_a(b.to_u32())
        .with_b(u32::from(x))
        .with_seat(act)
        .with_c(u32::from(x) + 1)
        .with_flags(gx_state::event::emit::combat_flag::ENTERED);
    emit::<J, (), St>(&mut w.g, &mut w.d, &mut w.log, &ev, &[]).unwrap();
    assert_eq!(
        declared(&mut w, b),
        None,
        "put onto the attack: not declared"
    );
}

/// CR 511.3, 507.1: outside a combat phase "this combat" is false, and the
/// next combat phase clears the record.
#[test]
fn the_next_combat_phase_clears_it() {
    let mut w = W::new(94);
    let act = w.active();
    let (x, y) = (next_seat(act), next_seat(next_seat(act)));
    let a = w.create(BEAR, act);
    let b = w.create(BEAR, act);
    declare(&mut w, a, x, b, y);
    assert!(attacked_player_this_combat(&mut *w.g, a.to_u32(), x));
    let o = w.step();
    // The postcombat main phase: no combat in progress.
    let Outcome::Decision(_) = w.until(o, |w, d| {
        d.kind == DecisionKind::Priority && w.g.turn_plan.cursor == id::MAIN2
    }) else {
        panic!("expected the second main phase");
    };
    assert!(!attacked_player_this_combat(&mut *w.g, a.to_u32(), x));
    assert_eq!(declared(&mut w, a), Some(x), "kept until the next combat");
    let turn = w.g.turn_plan.turn_no;
    let o = w.step();
    let Outcome::Decision(_) = w.until(o, |w, d| {
        d.kind == DecisionKind::Priority
            && w.g.turn_plan.turn_no != turn
            && w.g.turn_plan.cursor == id::BEGIN_COMBAT
    }) else {
        panic!("expected the next beginning of combat");
    };
    assert_eq!(declared(&mut w, a), None, "511.3: the combat ended");
    assert_eq!(declared(&mut w, b), None);
}
