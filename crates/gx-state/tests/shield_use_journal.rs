//! A spent `ShieldUse` journals its row once (CR 615.7, 615.8; 07 "Shield
//! lifetime"; D6). The free path saves the whole prior row (`SHIELD_ROW`,
//! which holds `remaining`), so the separate `SHIELD_REMAINING` record of the
//! in-place path is redundant for a shield the same event frees: one record
//! fewer per spent shield, and the row restore is what puts `remaining` back.
//!
//! Record bytes are an `UndoRec` header (8) plus the prior bytes padded to 8
//! (03 "Undo marks").

gx_alloc::install!();

use gx_state::event::{EmitStore, Event, EventKind as K, emit, open_mark, rollback};
use gx_state::journal::{NoJournal, Undo};
use gx_state::store::d07_replacement::Shield;
use gx_state::store::n4;

type St = n4::Store;
type Dv = n4::Derived;

/// Bytes of one undo record carrying `len` prior bytes (journal `pad8`).
const fn rec(len: usize) -> usize {
    8 + len.div_ceil(8) * 8
}

/// `SHIELD_FREE` (one u32 word) and `SHIELD_ROW` (the 16-byte row): the two
/// records the free path needs, and the whole cost of a spent shield.
const FREE_PATH: usize = rec(4) + rec(Shield::SIZE);

#[test]
fn a_spent_shield_journals_its_row_once_and_rolls_back_whole() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let live = Shield {
        recipient: 0x0001_0005,
        source: 0x0001_0007,
        remaining: 3,
        source_filter: 9,
        rider: 4,
        bits_controller: 0x21,
        flags: 0,
    };
    g.shields_free[0] &= !1;
    g.shields[0] = live;
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let at = g.regions().mb.head();
    let armed = gx_alloc::check::arm();
    // 3 of 3: the shield is spent, so the use frees its row.
    emit::<Undo, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &Event::new(K::ShieldUse, 1).with_b(3).with_c(0),
        &[],
    )
    .unwrap();
    assert_eq!(armed.disarm(), 0);
    let used = g.regions().mb.head() - at;
    assert_eq!(
        used, FREE_PATH,
        "one row record and one free-word record: the row save already holds `remaining`"
    );
    assert_ne!(g.shields_free[0] & 1, 0, "freed");
    assert!(g.shields[0] == Shield::ZERO, "the freed row is zero");
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert!(g.shields[0] == live, "rollback restores the row byte-equal");
    assert_eq!(g.shields_free[0] & 1, 0, "and the free bit");
}

/// A use that leaves the shield standing still journals `remaining` alone:
/// the row and the free word are untouched.
#[test]
fn a_partial_use_journals_remaining_alone() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let live = Shield {
        recipient: 0x0001_0005,
        source: 0x0001_0007,
        remaining: 5,
        source_filter: 9,
        rider: 4,
        bits_controller: 0x21,
        flags: 0,
    };
    g.shields_free[0] &= !1;
    g.shields[0] = live;
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let at = g.regions().mb.head();
    emit::<Undo, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &Event::new(K::ShieldUse, 1).with_b(2).with_c(0),
        &[],
    )
    .unwrap();
    assert_eq!(g.regions().mb.head() - at, rec(2), "the prior remaining");
    assert_eq!(g.shields[0].remaining, 3);
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert!(g.shields[0] == live, "rollback restores the row byte-equal");
}

/// No mark: nothing is journalled and the row is still freed.
#[test]
fn a_spent_shield_with_no_mark_journals_nothing() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    g.shields_free[0] &= !1;
    g.shields[0].remaining = 3;
    let at = g.regions().mb.head();
    let armed = gx_alloc::check::arm();
    emit::<NoJournal, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &Event::new(K::ShieldUse, 1).with_b(3).with_c(0),
        &[],
    )
    .unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(g.regions().mb.head(), at);
    assert_ne!(g.shields_free[0] & 1, 0);
    assert!(g.shields[0] == Shield::ZERO);
}
