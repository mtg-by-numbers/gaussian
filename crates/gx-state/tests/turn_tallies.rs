//! Per-seat this-turn tallies kept by the folds (CR 120.3a damage dealt to a
//! player, CR 700.4 dies, CR 500.4 "this turn" ends with the turn): damage
//! taken adds the amount, a `TurnBegin` zeroes it, and a mark rolls it back.
//! The `Tally` kind may not write the damage fold's id; it writes the move
//! ids gx-core emits (D-M1P-TALLY2).
//!
//! Design: docs/hld/03-events-journal.md, `DamageDealt`, `TurnBegin`;
//! docs/hld/01-store-identity-zones.md, tally ids.

gx_alloc::install!();

use gx_state::event::tally::{self, CREATURES_DIED, DAMAGE_TAKEN, NONLAND_ENTERED};
use gx_state::event::{EmitError, Event, EventKind as K, emit, facet, open_mark, rollback};
use gx_state::journal::{NoJournal, Undo};
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;

fn em(g: &mut St, d: &mut Dv, ev: Event) -> Result<ObjRef, EmitError> {
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[])
}

fn game() -> (Box<St>, Box<Dv>) {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let ev = Event::zone_move(
        0,
        0,
        pack_dest(zone::battlefield(4), Pos::Bottom),
        Cause::Create,
    )
    .with_b(100 | 1 << 24);
    em(&mut g, &mut d, ev).unwrap();
    (g, d)
}

/// CR 120.3a: damage dealt to a player adds its amount to that seat's tally,
/// combat or not, and touches no other seat.
#[test]
fn damage_to_a_player_adds_its_amount() {
    let (mut g, mut d) = game();
    let src = g.obj(0).unwrap().to_u32();
    for (n, flags) in [(3, 0), (4, 1)] {
        let ev = Event::new(K::DamageDealt, 1)
            .with_a(src)
            .with_b(2)
            .with_c(n)
            .with_flags(flags);
        em(&mut g, &mut d, ev).unwrap();
    }
    assert_eq!(g.history[2][DAMAGE_TAKEN], 7);
    assert_eq!(g.history[1][DAMAGE_TAKEN], 0);
    // Damage to an object is not damage to a player.
    let ev = Event::new(K::DamageDealt, 1)
        .with_a(src)
        .with_b(src)
        .with_c(5);
    em(&mut g, &mut d, ev).unwrap();
    assert_eq!(g.history[2][DAMAGE_TAKEN], 7);
}

/// CR 500.4: the next `TurnBegin` zeroes each folded tally.
#[test]
fn turn_begin_zeroes_the_fold_tallies() {
    let (mut g, mut d) = game();
    for id in [CREATURES_DIED, DAMAGE_TAKEN, NONLAND_ENTERED] {
        g.history[2][id] = 3;
    }
    em(&mut g, &mut d, Event::new(K::TurnBegin, 0).with_seat(0)).unwrap();
    for id in [CREATURES_DIED, DAMAGE_TAKEN, NONLAND_ENTERED] {
        assert_eq!(g.history[2][id], 0);
    }
}

/// A mark restores the tally (03 "Algorithms").
#[test]
fn rollback_restores_damage_taken() {
    let (mut g, mut d) = game();
    let src = g.obj(0).unwrap().to_u32();
    let snap = *g;
    let mark = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let ev = Event::new(K::DamageDealt, 1)
        .with_a(src)
        .with_b(2)
        .with_c(6);
    emit::<Undo, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
    assert_eq!(g.history[2][DAMAGE_TAKEN], 6);
    let mut buf = [Event::ZERO; 16];
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), mark, &mut buf, &[]).unwrap();
    assert!(*g == snap);
}

/// The ids below `FIRST` are `TALLY` facet. The `Tally` kind may not write
/// the damage fold's id, and writes the two move ids gx-core's `act` emits
/// beside a move (D-M1P-TALLY2; CR 700.4, 110.1), adding its count.
#[test]
fn fold_ids_are_tally_facet_and_only_move_ids_are_tally_writable() {
    for id in [CREATURES_DIED, DAMAGE_TAKEN, NONLAND_ENTERED] {
        assert_eq!(tally::facet_of(id), facet::TALLY);
        assert!(id < tally::FIRST);
    }
    let (mut g, mut d) = game();
    let ev = Event::new(K::Tally, 1)
        .with_seat(0)
        .with_c(DAMAGE_TAKEN as u32 | 1 << 8);
    assert!(em(&mut g, &mut d, ev).is_err());
    for id in [CREATURES_DIED, NONLAND_ENTERED] {
        for _ in 0..2 {
            let ev = Event::new(K::Tally, 1)
                .with_seat(3)
                .with_c(id as u32 | 2 << 8);
            em(&mut g, &mut d, ev).unwrap();
        }
        assert_eq!(g.history[3][id], 4);
        assert_eq!(g.history[0][id], 0);
    }
}
