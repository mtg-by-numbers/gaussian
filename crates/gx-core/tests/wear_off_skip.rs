//! wear-off-skip: cleanup removes all damage (CR 514.2) through one
//! `ClearDamage` per damaged or deathtouch-marked permanent, and walks the
//! battlefield for them only while the store header's damaged count is not
//! zero (D-P3, #392). The probe is a damaged creature hidden from the
//! count: its damage outlives the cleanup, so the walk did not run.

gx_alloc::install!();

mod step_end_support;
use step_end_support::W;

/// No damage: the turn's cleanup stages no `ClearDamage`.
#[test]
fn a_cleanup_with_nothing_damaged_clears_nothing() {
    let (mut w, d) = W::new();
    w.put(d.seat);
    let turn = w.g.turn_plan.turn_no;
    w.past_turn(d, turn);
    assert_eq!(w.clears(), 0);
}

/// One damaged creature: exactly one `ClearDamage`, its damage gone and
/// the count back to zero (514.2).
#[test]
fn one_damaged_creature_is_cleared_once() {
    let (mut w, d) = W::new();
    let a = w.put(d.seat);
    w.put(d.seat);
    w.hurt(a, 1);
    assert_eq!(w.g.header.damaged, 1);
    let turn = w.g.turn_plan.turn_no;
    w.past_turn(d, turn);
    assert_eq!(w.clears(), 1);
    assert_eq!(w.g.slots[a.slot as usize].damage, 0);
    assert_eq!(w.g.header.damaged, 0);
}

/// The probe: with the count hidden the walk is skipped, so the damage
/// stays.
#[test]
fn a_zero_count_skips_the_walk() {
    let (mut w, d) = W::new();
    let a = w.put(d.seat);
    w.hurt(a, 1);
    w.g.header.damaged = 0;
    let turn = w.g.turn_plan.turn_no;
    w.past_turn(d, turn);
    assert_eq!(w.clears(), 0, "no walk, no ClearDamage");
    assert_eq!(w.g.slots[a.slot as usize].damage, 1);
}
