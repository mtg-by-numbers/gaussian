//! "When this Class becomes level N" triggers (CR 717.2a, 603.2): a level
//! change fires only the row of the level just reached, on the Class itself.

use super::*;

/// Levels CLASS_CARD up through `bar` and returns the controller's life gain.
fn level_up(w: &mut World, dec: Decision, bar: u32, seat: u8) -> (Decision, i32) {
    let before = w.g.seats[usize::from(seat)].life;
    let dec = w.take(dec, bar);
    let dec = w.resolve_stack(dec);
    (dec, w.g.seats[usize::from(seat)].life - before)
}

#[test]
fn becomes_level_n_fires_only_the_level_reached() {
    let mut w = World::new(0xC1A5_571A);
    let armed = gx_alloc::check::arm();
    let up = w.drive_to(|_, d| d.kind == DecisionKind::Priority);
    let seat = up.seat;
    let cls = w.put_bf(CLASS_CARD, seat);
    for _ in 0..4 {
        w.put_bf(FOREST, seat);
    }
    let dec = w.drive_to(|g, d| {
        d.kind == DecisionKind::Priority && d.seat == seat && g.turn_plan.cursor == id::MAIN1
    });
    let bar_l2 = code(class::ACTIVATE, activate::operand(cls.slot, 1));
    let bar_l3 = code(class::ACTIVATE, activate::operand(cls.slot, 3));

    // 1 -> 2 puts the level-2 trigger on the stack (gain 2), not level 3's.
    let (dec, gain) = level_up(&mut w, dec, bar_l2, seat);
    assert_eq!(gain, 2, "level 2 trigger only (CR 717.2a)");

    // 2 -> 3 fires the level-3 trigger (gain 3) and not level 2's again.
    let (_dec, gain) = level_up(&mut w, dec, bar_l3, seat);
    assert_eq!(gain, 3, "level 3 trigger only (CR 717.2a, 603.2)");
    assert_eq!(armed.disarm(), 0);
}
