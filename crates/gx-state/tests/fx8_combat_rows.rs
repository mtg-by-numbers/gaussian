//! Combat rows (docs/hld/10-combat.md "Data"; CR 506.4, 508.1b, 509.1a): an
//! attacked permanent has one `ATTACKED` row beside its attackers' rows, and
//! a blocker is paired with one attacker at most once. Every emit runs armed
//! with zero allocations.

gx_alloc::install!();

use gx_state::event::emit::{combat_at, combat_role};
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

/// CR 509.1a: the same blocker cannot block the same attacker twice; the
/// second identical `DeclareBlocker` is refused and changes nothing (B-F37).
#[test]
fn a_blocker_is_not_paired_twice_with_one_attacker() {
    let (mut g, mut d) = game();
    let x = put(&mut g, &mut d, 10, 0);
    let y = put(&mut g, &mut d, 11, 1);
    em(&mut g, &mut d, attack(x, 1)).unwrap();
    em(&mut g, &mut d, block(y, x)).unwrap();
    let snap = *g;
    let armed = gx_alloc::check::arm();
    let r = em(&mut g, &mut d, block(y, x));
    assert_eq!(armed.disarm(), 0);
    assert_eq!(r, Err(EmitError::BadOperand(K::DeclareBlocker)));
    assert!(*g == snap, "a refused block writes nothing");
}

/// CR 506.4, 508.1b: attacking a planeswalker writes its `ATTACKED` row once,
/// however many attackers it has; removing it leaves the attackers; the last
/// removal clears the table; rolling back is byte-equal (B-F16 d).
#[test]
fn an_attacked_object_has_one_attacked_row() {
    let (mut g, mut d) = game();
    let x = put(&mut g, &mut d, 10, 0);
    let z = put(&mut g, &mut d, 12, 0);
    let w = put(&mut g, &mut d, 11, 1);
    let snap = *g;
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let armed = gx_alloc::check::arm();
    em(&mut g, &mut d, attack(x, w.to_u32())).unwrap();
    assert_eq!(rows(&g), 2, "the attacker and the attacked object");
    assert_eq!(g.combatants[1].obj, w.to_u32());
    assert_eq!(
        g.combatants[1].flags & combat_role::MASK,
        combat_role::ATTACKED
    );
    assert_eq!(g.slots[11].status & status::ATTACKING, 0);
    em(&mut g, &mut d, attack(z, w.to_u32())).unwrap();
    assert_eq!(rows(&g), 3, "no second row for the same object");
    assert_eq!(g.combatants[2].obj, z.to_u32());
    em(&mut g, &mut d, remove(w)).unwrap();
    assert_eq!(g.combatants[1].obj, 0);
    assert_eq!(rows(&g), 3);
    em(&mut g, &mut d, remove(x)).unwrap();
    em(&mut g, &mut d, remove(z)).unwrap();
    assert_eq!(rows(&g), 0, "the last removal clears the table");
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!(*g == snap, "byte-equal after rollback");
}

/// CR 506.4: the attacked object leaving the battlefield clears its row in
/// the move's own fold, as any combatant's.
#[test]
fn an_attacked_object_that_leaves_loses_its_row() {
    let (mut g, mut d) = game();
    let x = put(&mut g, &mut d, 10, 0);
    let w = put(&mut g, &mut d, 11, 1);
    em(&mut g, &mut d, attack(x, w.to_u32())).unwrap();
    let to = pack_dest(zone::graveyard(1), Pos::Top);
    em(
        &mut g,
        &mut d,
        Event::zone_move(2, w.to_u32(), to, Cause::Destroy),
    )
    .unwrap();
    assert_eq!(g.combatants[1].obj, 0);
    assert_eq!(g.combatants[0].obj, x.to_u32());
}
