//! Left rows of the combat table (CR 508.5, 506.4, 511.3, 800.4a): the player a creature was
//! attacking before it left combat, how the table makes room for them, and when they go.
//! Every rollback is byte-equal. Design: docs/hld/10-combat.md.

gx_alloc::install!();

use gx_state::event::emit::{COMBAT_ENDS, combat_at, left_defending, left_rows};
use gx_state::event::{EmitError, Event, EventKind as K, emit, open_mark, rollback};
use gx_state::journal::Undo;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;

/// A four-seat game with `n` permanents of seat 0 in slots `0..n`.
fn game(n: u16) -> (Box<St>, Box<Dv>) {
    let mut g = Box::new(St::EMPTY);
    g.header.seat_fields[0] = 4;
    for i in 0..n {
        g.create(i, 100 + i, 0, 0, zone::battlefield(4), Pos::Bottom)
            .unwrap();
    }
    (g, Box::new(Dv::ZERO))
}

fn em(g: &mut St, d: &mut Dv, ev: Event) -> Result<ObjRef, EmitError> {
    emit::<Undo, (), St>(g, d, &mut (), &ev, &[])
}

fn attack(a: ObjRef, seat: u32) -> Event {
    Event::new(K::DeclareAttacker, 1)
        .with_a(a.to_u32())
        .with_b(seat)
        .with_c(seat + 1)
}

fn leave(a: ObjRef) -> Event {
    Event::new(K::RemoveFromCombat, 1).with_a(a.to_u32())
}

fn said(g: &St, o: ObjRef) -> u8 {
    left_defending(&g.combatants, o.to_u32())
}

fn count(g: &St) -> usize {
    let at = combat_at::N_COMBATANTS;
    usize::from(u16::from_le_bytes([g.combat[at], g.combat[at + 1]]))
}

/// Runs `f` under an undo mark: after the rollback the store is what it was, byte for byte.
fn undone(g: &mut St, d: &mut Dv, f: impl FnOnce(&mut St, &mut Dv)) {
    let before = (g.combatants, g.combat, g.slots.to_vec());
    let h = open_mark::<Undo, (), St>(g, &()).unwrap();
    f(g, d);
    rollback::<Undo, (), St>(g, d, &mut (), h, &mut [], &[]).unwrap();
    assert!(before.0 == g.combatants, "combatants");
    assert_eq!(before.1, g.combat);
    assert!(before.2 == g.slots.to_vec(), "slots");
}

#[test]
fn a_removed_attacker_leaves_its_defending_player() {
    let (mut g, mut d) = game(2);
    let [a, b] = [0, 1].map(|i| g.obj(i).unwrap());
    em(&mut g, &mut d, attack(a, 1)).unwrap();
    em(&mut g, &mut d, attack(b, 2)).unwrap();
    undone(&mut g, &mut d, |g, d| {
        em(g, d, leave(a)).unwrap();
        em(g, d, leave(b)).unwrap();
        assert_eq!((count(g), left_rows(&g.combatants)), (0, 2));
        assert_eq!([said(g, a), said(g, b)], [2, 3]);
    });
    // CR 400.7: a creature that dies is named as it was in combat.
    em(
        &mut g,
        &mut d,
        Event::new(K::ZoneMove, 1)
            .with_a(a.to_u32())
            .with_c(pack_dest(zone::graveyard(0), Pos::Top))
            .with_cause(Cause::Destroy as u8),
    )
    .unwrap();
    assert_eq!((count(&g), said(&g, a)), (2, 2));
}

/// One left row for each creature: what it attacked last.
#[test]
fn a_creature_that_attacks_twice_has_one_left_row() {
    let (mut g, mut d) = game(2);
    let [a, b] = [0, 1].map(|i| g.obj(i).unwrap());
    em(&mut g, &mut d, attack(b, 1)).unwrap();
    for seat in [1, 3] {
        em(&mut g, &mut d, attack(a, seat)).unwrap();
        em(&mut g, &mut d, leave(a)).unwrap();
    }
    assert_eq!((left_rows(&g.combatants), said(&g, a)), (1, 4));
}

/// Left rows never take a combatant's place: the oldest go, and the table takes as many attackers
/// as it does with none.
#[test]
fn a_full_table_drops_the_oldest_left_row_first() {
    let cap = St::EMPTY.combatants.len();
    let (mut g, mut d) = game(cap as u16 + 2);
    let o = |g: &St, i: usize| g.obj(i as u16).unwrap();
    // All but two leave combat; the rows they had stay counted while a combatant is left.
    for i in 0..3 {
        let a = o(&g, i);
        em(&mut g, &mut d, attack(a, 1 + i as u32)).unwrap();
        em(&mut g, &mut d, leave(a)).unwrap();
    }
    assert_eq!((count(&g), left_rows(&g.combatants)), (0, 3));
    for i in 3..cap {
        let a = o(&g, i);
        em(&mut g, &mut d, attack(a, 1)).unwrap();
    }
    assert_eq!((count(&g), left_rows(&g.combatants)), (cap - 3, 3));
    undone(&mut g, &mut d, |g, d| {
        em(g, d, attack(o(g, cap), 1)).unwrap();
        let left = [0, 1, 2].map(|i| said(g, o(g, i)));
        assert_eq!((left_rows(&g.combatants), left), (2, [0, 3, 4]));
        // One that leaves now takes the place of the oldest left row.
        em(g, d, leave(o(g, 3))).unwrap();
        let left = [0, 1, 2, 3].map(|i| said(g, o(g, i)));
        assert_eq!((left_rows(&g.combatants), left), (2, [0, 0, 4, 2]));
    });
    for i in 0..3 {
        let a = o(&g, i);
        em(&mut g, &mut d, attack(a, 1)).unwrap();
    }
    assert_eq!((count(&g), left_rows(&g.combatants)), (cap, 0));
    let more = attack(o(&g, cap), 1);
    assert!(matches!(
        em(&mut g, &mut d, more),
        Err(EmitError::Capacity(_))
    ));
}

/// CR 511.3: they go as the combat phase ends, with its last removals or by a row of their own.
#[test]
fn the_end_of_combat_takes_the_left_rows() {
    let (mut g, mut d) = game(2);
    let [a, b] = [0, 1].map(|i| g.obj(i).unwrap());
    for o in [a, b] {
        em(&mut g, &mut d, attack(o, 1)).unwrap();
    }
    em(&mut g, &mut d, leave(a)).unwrap();
    undone(&mut g, &mut d, |g, d| {
        em(g, d, leave(b).with_flags(COMBAT_ENDS)).unwrap();
        assert_eq!((count(g), left_rows(&g.combatants)), (0, 0));
    });
    em(&mut g, &mut d, leave(b)).unwrap();
    undone(&mut g, &mut d, |g, d| {
        let end = Event::new(K::RemoveFromCombat, 1).with_flags(COMBAT_ENDS);
        em(g, d, end).unwrap();
        assert_eq!(left_rows(&g.combatants), 0);
    });
    let none = Event::new(K::RemoveFromCombat, 1);
    assert!(em(&mut g, &mut d, none).is_err());
}

/// CR 800.4a: the left rows of attacks on a player who leaves go, and all of them with the
/// attacking player.
#[test]
fn a_departing_player_takes_its_left_rows() {
    let (mut g, mut d) = game(3);
    let o = [0, 1, 2].map(|i| g.obj(i).unwrap());
    for (i, &a) in o.iter().enumerate() {
        em(&mut g, &mut d, attack(a, 1 + i as u32)).unwrap();
        em(&mut g, &mut d, leave(a)).unwrap();
    }
    for (seat, want) in [(2, [2, 0, 4]), (0, [0, 0, 0])] {
        undone(&mut g, &mut d, |g, d| {
            em(g, d, Event::new(K::SeatLeaves, 1).with_b(1 << seat)).unwrap();
            assert_eq!(o.map(|a| said(g, a)), want);
        });
    }
}
