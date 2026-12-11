//! Per-object this-turn history flags (`gx_state::facts`: bits 53 to 56, ids
//! 46 to 49) are cleared across every seat's permanents when the next turn
//! begins, while unrelated designations stay intact and an undo mark restores
//! them byte-equally (CR 120.2a, 120.3, 403.4, 508.6, 514.2).

gx_alloc::install!();

mod combat_support;
use combat_support::*;
use gx_state::event::{Event, EventKind as K, emit, open_mark, rollback};
use gx_state::facts;

fn designate(w: &mut W, o: ObjRef, id: u8) {
    let ev = Event::new(K::Designate, 1)
        .with_a(o.to_u32())
        .with_c(u32::from(id));
    emit::<J, (), St>(&mut w.g, &mut w.d, &mut w.log, &ev, &[]).unwrap();
}

#[test]
fn turn_boundary_clears_all_four_turn_history_flags_and_keeps_other_designations() {
    let mut w = W::new(3607);
    let active = w.active();
    let other = next_seat(active);
    let a = w.create(BEAR, active);
    let b = w.create(BEAR, other);

    for id in [
        facts::id::ENTERED_THIS_TURN,
        facts::id::WAS_DEALT_DAMAGE_THIS_TURN,
        facts::id::ATTACKED_THIS_TURN,
        facts::id::DEALT_DAMAGE_THIS_TURN,
    ] {
        designate(&mut w, a, id);
        designate(&mut w, b, id);
    }
    // Unrelated permanent designation must survive the turn boundary.
    designate(&mut w, a, facts::id::MONSTROUS);
    assert_eq!(
        facts::get(w.g.facts[usize::from(a.slot)], facts::TURN_HISTORY),
        0b1111
    );
    assert_eq!(
        facts::get(w.g.facts[usize::from(b.slot)], facts::TURN_HISTORY),
        0b1111
    );

    let turn0 = w.g.turn_plan.turn_no;
    let snap = *w.g;
    let m = open_mark::<J, (), St>(&mut w.g, &w.log).unwrap();

    // Advance by passing priority until the next turn begins.
    let o = w.step();
    let Outcome::Decision(_) = w.until(o, |w, _| w.g.turn_plan.turn_no > turn0) else {
        panic!("expected decision on next turn");
    };

    assert_eq!(
        facts::get(w.g.facts[usize::from(a.slot)], facts::TURN_HISTORY),
        0,
        "active seat permanent's turn-history bits cleared"
    );
    assert_eq!(
        facts::get(w.g.facts[usize::from(b.slot)], facts::TURN_HISTORY),
        0,
        "non-active seat permanent's turn-history bits cleared"
    );
    assert_eq!(
        facts::get(w.g.facts[usize::from(a.slot)], facts::MONSTROUS),
        1,
        "unrelated designation kept"
    );

    rollback::<J, (), St>(&mut w.g, &mut w.d, &mut w.log, m, &mut [], &[]).unwrap();
    assert!(*w.g == snap, "rollback across turn boundary is byte-equal");
}
