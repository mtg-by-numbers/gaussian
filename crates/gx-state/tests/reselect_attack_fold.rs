//! The `ReselectAttack` fold (docs/hld/03-events-journal.md, kind 94; CR
//! 508.7a, 506.2, 802.2): it rewrites one attacker row's `target` and nothing
//! the declaration recorded: `declared_target`, the header's `attacked_seats`
//! and its declared flag stay. The new defender joins `defending`, an
//! attacked permanent gets its `ATTACKED` row, the attacking seat and a
//! non-attacker are refused, and a rollback is byte-equal. Every emit runs
//! armed with zero allocations.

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

/// A permanent in slot `slot` on the battlefield under `seat`.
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

fn reselect(a: ObjRef, target: u32) -> Event {
    Event::new(K::ReselectAttack, 1)
        .with_a(a.to_u32())
        .with_b(target)
}

fn rows(g: &St) -> u16 {
    u16::from_le_bytes([
        g.combat[combat_at::N_COMBATANTS],
        g.combat[combat_at::N_COMBATANTS + 1],
    ])
}

/// CR 508.7a: seat 0's attacker of seat 1 is reselected to seat 2, then to a
/// permanent seat 3 controls. Only `target` moves; the declaration's record
/// stays; `defending` gains each new defender (802.2 keeps seat 1).
#[test]
fn a_reselect_rewrites_only_the_target_and_rolls_back() {
    let (mut g, mut d) = game();
    let x = put(&mut g, &mut d, 10, 0);
    let pw = put(&mut g, &mut d, 12, 3);
    em(&mut g, &mut d, attack(x, 1)).unwrap();
    let flags = g.combat[combat_at::FLAGS];
    let snap = *g;
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let armed = gx_alloc::check::arm();
    em(&mut g, &mut d, reselect(x, 2)).unwrap();
    assert_eq!(g.combatants[0].target, 2);
    assert_eq!(g.combatants[0].declared_target, 1, "508.7a: as declared");
    assert_eq!(
        g.combat[combat_at::ATTACKED_SEATS],
        1 << 1,
        "not attacked again"
    );
    assert_eq!(g.combat[combat_at::FLAGS], flags);
    assert_eq!(g.combat[combat_at::DEFENDING], 1 << 1 | 1 << 2);
    assert_eq!(rows(&g), 1);
    em(&mut g, &mut d, reselect(x, pw.to_u32())).unwrap();
    assert_eq!(g.combatants[0].target, pw.to_u32());
    assert_eq!(rows(&g), 2, "the attacked permanent's row");
    assert_eq!(g.combatants[1].obj, pw.to_u32());
    assert_eq!(
        g.combatants[1].flags & combat_role::MASK,
        combat_role::ATTACKED
    );
    assert_eq!(g.combat[combat_at::DEFENDING], 1 << 1 | 1 << 2 | 1 << 3);
    assert_ne!(g.slots[10].status & status::ATTACKING, 0);
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!(*g == snap, "byte-equal after rollback");
}

/// The attacking seat itself, a creature not attacking and a blocker are
/// refused; nothing is written.
#[test]
fn a_reselect_refuses_bad_operands() {
    let (mut g, mut d) = game();
    let x = put(&mut g, &mut d, 10, 0);
    let y = put(&mut g, &mut d, 11, 1);
    let z = put(&mut g, &mut d, 13, 0);
    em(&mut g, &mut d, attack(x, 1)).unwrap();
    em(
        &mut g,
        &mut d,
        Event::new(K::DeclareBlocker, 1)
            .with_a(y.to_u32())
            .with_b(x.to_u32()),
    )
    .unwrap();
    let snap = *g;
    let bad = Err(EmitError::BadOperand(K::ReselectAttack));
    assert_eq!(em(&mut g, &mut d, reselect(x, 0)), bad, "own seat");
    assert_eq!(em(&mut g, &mut d, reselect(z, 2)), bad, "not attacking");
    assert_eq!(em(&mut g, &mut d, reselect(y, 2)), bad, "a blocker");
    assert!(*g == snap);
}
