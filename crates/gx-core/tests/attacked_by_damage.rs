//! The attack target an attacking object reads (CR 120.3, 506.3, 508.1b):
//! the combat table's attacker row names the seat (or the planeswalker) it
//! attacks now, a creature that is not attacking has none, and a game that
//! has not declared attackers has none for anyone. Four seats; every engine
//! call runs armed with zero allocations.

gx_alloc::install!();

mod combat_support;
use combat_support::*;
use gx_core::exec::each::attacked_by::target;
use gx_state::event::EmitStore;

/// CR 508.1b: an attacker's target is the seat it was declared against, and
/// a creature that stayed home has none.
#[test]
fn an_attacker_reads_the_seat_it_attacks() {
    let mut w = W::new(91);
    let a = w.active();
    let def = next_seat(a);
    let beast = w.create(BEAR, a);
    let home = w.create(BEAR, a);
    let before = target(&w.g.regions(), usize::from(beast.slot));
    assert_eq!(before, None, "no combat yet");
    let _ = w.declare_attackers(&[(beast, def)]);
    let r = w.g.regions();
    assert_eq!(target(&r, usize::from(beast.slot)), Some(u32::from(def)));
    assert_eq!(target(&r, usize::from(home.slot)), None);
}

/// CR 508.1b: each attacker reads its own target when two attack different
/// seats.
#[test]
fn two_attackers_read_their_own_seats() {
    let mut w = W::new(92);
    let a = w.active();
    let (one, two) = (next_seat(a), next_seat(next_seat(a)));
    let x = w.create(BEAR, a);
    let y = w.create(BEAR, a);
    let _ = w.declare_attackers(&[(x, one), (y, two)]);
    let r = w.g.regions();
    assert_eq!(target(&r, usize::from(x.slot)), Some(u32::from(one)));
    assert_eq!(target(&r, usize::from(y.slot)), Some(u32::from(two)));
}
