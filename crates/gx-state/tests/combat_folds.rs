//! The `COMBAT` folds (docs/hld/10-combat.md "Data", "Read-sets and
//! write-sets"; CR 506.4, 508.1, 509.1, 509.1h, 511.3; D4, D6): every fold
//! journals before it writes, so a rollback is byte-equal; a combatant's zone
//! move clears its row in the move's own fold; the last removal clears the
//! table. Every emit runs armed with zero allocations.

gx_alloc::install!();

use gx_state::event::emit::{combat_at, combat_flag, combat_role};
use gx_state::event::{EmitError, Event, EventKind as K, emit, open_mark, rollback};
use gx_state::journal::Undo;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};

type St = n4::Store;
type Dv = n4::Derived;

fn game() -> (Box<St>, Box<Dv>) {
    let mut g = Box::new(St::EMPTY);
    g.header.seat_fields[0] = 4;
    (g, Box::new(Dv::ZERO))
}

fn em(g: &mut St, d: &mut Dv, ev: Event) -> Result<ObjRef, EmitError> {
    emit::<Undo, (), St>(g, d, &mut (), &ev, &[])
}

/// A creature in slot `slot` on the battlefield under `seat`.
fn put(g: &mut St, d: &mut Dv, slot: u16, seat: u8) -> ObjRef {
    let to = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
    let ev = Event::zone_move(0, slot as u32, to, Cause::Create).with_b(1 | (seat as u32) << 24);
    let r = em(g, d, ev).unwrap();
    g.slots[slot as usize].set_controller(seat);
    r
}

fn attack(a: ObjRef, target: u32) -> Event {
    Event::new(K::DeclareAttacker, 1)
        .with_a(a.to_u32())
        .with_b(target)
}

fn block(b: ObjRef, a: ObjRef) -> Event {
    Event::new(K::DeclareBlocker, 1)
        .with_a(b.to_u32())
        .with_b(a.to_u32())
}

fn remove(o: ObjRef) -> Event {
    Event::new(K::RemoveFromCombat, 1).with_a(o.to_u32())
}

fn rows(g: &St) -> u16 {
    u16::from_le_bytes([
        g.combat[combat_at::N_COMBATANTS],
        g.combat[combat_at::N_COMBATANTS + 1],
    ])
}

/// CR 508.1, 509.1a, 509.1h, 511.3: declare, block, remove: the rows, pairs,
/// status bits and header follow; the blocked attacker stays blocked when
/// its blocker is removed; the last removal clears the table; rolling back
/// to the mark is byte-equal.
#[test]
fn combat_folds_declare_block_remove_and_roll_back() {
    let (mut g, mut d) = game();
    let x = put(&mut g, &mut d, 10, 0);
    let y = put(&mut g, &mut d, 11, 1);
    let snap = *g;
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let armed = gx_alloc::check::arm();
    em(&mut g, &mut d, attack(x, 1)).unwrap();
    em(&mut g, &mut d, block(y, x)).unwrap();
    assert_eq!(rows(&g), 2);
    assert_eq!(g.combat[combat_at::DEFENDING], 1 << 1);
    assert_eq!(g.combat[combat_at::ATTACKED_SEATS], 1 << 1);
    assert_eq!(
        g.combatants[0].flags & combat_role::MASK,
        combat_role::ATTACKER
    );
    assert_ne!(g.combatants[0].flags & combat_flag::BLOCKED, 0);
    assert_eq!(
        g.combatants[1].flags & combat_role::MASK,
        combat_role::BLOCKER
    );
    assert_eq!(
        (g.block_pairs[0].blocker, g.block_pairs[0].attacker),
        (1, 0)
    );
    assert_ne!(g.slots[10].status & status::ATTACKING, 0);
    assert_ne!(g.slots[11].status & status::BLOCKING, 0);
    em(&mut g, &mut d, remove(y)).unwrap();
    assert_eq!(g.slots[11].status & status::BLOCKING, 0);
    assert_ne!(g.combatants[0].flags & combat_flag::BLOCKED, 0, "509.1h");
    assert_eq!(g.block_pairs[0].blocker, 0xFFFF);
    em(&mut g, &mut d, remove(x)).unwrap();
    assert_eq!(rows(&g), 0, "511.3: the table is cleared");
    assert_eq!(g.combat[combat_at::DEFENDING], 0);
    assert_eq!(g.slots[10].status & status::ATTACKING, 0);
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!(*g == snap, "byte-equal after rollback");
}

/// CR 506.4: a combatant's `ZoneMove` clears its row in the move's fold, no
/// `RemoveFromCombat` needed; rollback restores the row with the move.
#[test]
fn combat_a_zone_move_clears_the_movers_row() {
    let (mut g, mut d) = game();
    let x = put(&mut g, &mut d, 10, 0);
    let y = put(&mut g, &mut d, 11, 1);
    em(&mut g, &mut d, attack(x, 1)).unwrap();
    em(&mut g, &mut d, block(y, x)).unwrap();
    let snap = *g;
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let armed = gx_alloc::check::arm();
    let to = pack_dest(zone::graveyard(1), Pos::Top);
    em(
        &mut g,
        &mut d,
        Event::zone_move(2, y.to_u32(), to, Cause::Destroy),
    )
    .unwrap();
    assert_eq!(g.combatants[1].obj, 0);
    assert_eq!(rows(&g), 2, "the attacker's row stays");
    assert_ne!(g.combatants[0].flags & combat_flag::BLOCKED, 0);
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!(*g == snap);
}

/// The folds refuse what 10 rules out, changing nothing: attacking your own
/// seat, a second declaration of one attacker, blocking a non-attacker, and
/// removing a non-combatant.
#[test]
fn combat_folds_refuse_bad_operands() {
    let (mut g, mut d) = game();
    let x = put(&mut g, &mut d, 10, 0);
    let y = put(&mut g, &mut d, 11, 1);
    let snap = *g;
    let armed = gx_alloc::check::arm();
    let bad = EmitError::BadOperand;
    assert_eq!(
        em(&mut g, &mut d, attack(x, 0)),
        Err(bad(K::DeclareAttacker))
    );
    assert_eq!(em(&mut g, &mut d, block(y, x)), Err(bad(K::DeclareBlocker)));
    assert_eq!(em(&mut g, &mut d, remove(x)), Err(bad(K::RemoveFromCombat)));
    assert_eq!(armed.disarm(), 0);
    assert!(*g == snap);
    em(&mut g, &mut d, attack(x, 1)).unwrap();
    assert_eq!(
        em(&mut g, &mut d, attack(x, 2)),
        Err(bad(K::DeclareAttacker))
    );
}

/// CR 506.4: a permanent whose controller changes is removed from combat in
/// the `ControlChange` fold: an attacker that is stolen leaves its row, its
/// blocker's pair loses it, its `ATTACKING` bit clears, and it is summoning
/// sick under the new controller once a turn has begun (302.6). Rollback is
/// byte-equal.
#[test]
fn combat_a_control_change_removes_from_combat() {
    let (mut g, mut d) = game();
    g.turn_plan.turn_no = 1;
    let x = put(&mut g, &mut d, 10, 0);
    let y = put(&mut g, &mut d, 11, 1);
    em(&mut g, &mut d, attack(x, 1)).unwrap();
    em(&mut g, &mut d, block(y, x)).unwrap();
    let snap = *g;
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let armed = gx_alloc::check::arm();
    let steal = Event::new(K::ControlChange, 2)
        .with_a(x.to_u32())
        .with_seat(2);
    em(&mut g, &mut d, steal).unwrap();
    assert_eq!(g.slots[10].controller(), 2);
    assert_eq!(g.combatants[0].obj, 0, "506.4: the attacker's row is gone");
    assert_eq!(g.slots[10].status & status::ATTACKING, 0);
    assert_ne!(g.slots[10].status & status::SICK, 0, "302.6");
    assert_eq!(g.slots[11].controller(), 1, "the blocker stays");
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!(*g == snap, "byte-equal after rollback");
}

/// CR 508.4: a creature put onto the battlefield attacking (the entered
/// flag) is attacking, but its seat did not attack: the header's
/// `attacked_seats` stays clear until a declared attacker sets it ("if you
/// attacked this turn" reads it).
#[test]
fn combat_an_entered_attacker_does_not_mark_its_seat_as_having_attacked() {
    let (mut g, mut d) = game();
    let x = put(&mut g, &mut d, 10, 0);
    let y = put(&mut g, &mut d, 11, 0);
    em(&mut g, &mut d, attack(x, 1).with_flags(1)).unwrap();
    assert_ne!(g.slots[10].status & status::ATTACKING, 0);
    assert_eq!(g.combat[combat_at::DEFENDING], 1 << 1);
    assert_eq!(g.combat[combat_at::ATTACKED_SEATS], 0, "508.4");
    em(&mut g, &mut d, attack(y, 2)).unwrap();
    assert_eq!(g.combat[combat_at::ATTACKED_SEATS], 1 << 2);
}
