//! Ring quiet-path invariant (docs/hld/03-events-journal.md "No listener";
//! CR 701.54c for the Ring combat triggers).
//!
//! `ring_active` is an O(1) pre-gate that only checks whether the `ce` pool
//! has any live record. `has_combat_damage` must still
//! require a Ring emblem (a seat whose `ring_level` fact, D-ARCH1, is above 0)
//! before leaving the quiet path for combat events when no seat holds
//! monarch or initiative. Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_core::trigger::inherent::{has_combat_damage, ring_active};
use gx_state::event::emit::{RECORD_WORDS, dur, record_to_words};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;

const NON_RING_LINK: u16 = 1;
const COMBAT_FLAG: u8 = 1;

fn create_obj(g: &mut St, d: &mut Dv, slot: usize, dest_zone: u8, owner: u8) -> u32 {
    let card: u16 = 1;
    let ev = Event::zone_move(
        0,
        slot as u32 | (u32::from(card) << 16),
        pack_dest(dest_zone, Pos::Top),
        Cause::Create,
    )
    .with_b(u32::from(card) | (u32::from(owner) << 24));
    let mut log = ();
    emit::<NoJournal, (), St>(g, d, &mut log, &ev, &[]).unwrap();
    ObjRef {
        slot: slot as u16,
        incarnation: g.slots[slot].incarnation,
    }
    .to_u32()
}

fn add_ce(g: &mut St, d: &mut Dv, row: u32) {
    let mut words = [0u16; RECORD_WORDS];
    let rec = CeRecord {
        dur_kind: dur::END_OF_TURN,
        ..CeRecord::ZERO
    };
    assert!(record_to_words(&rec, &mut words));
    let ev = Event::new(K::CeAdd, 0).with_c(row);
    let mut log = ();
    emit::<NoJournal, (), St>(g, d, &mut log, &ev, &words).unwrap();
}

fn add_link(g: &mut St, d: &mut Dv, owner: u32, link: u16, value: u16) {
    let ev = Event::new(K::LinkSet, 0)
        .with_a(owner)
        .with_b(u32::from(link) | (u32::from(value) << 16));
    let mut log = ();
    emit::<NoJournal, (), St>(g, d, &mut log, &ev, &[]).unwrap();
}

/// Quiet-path invariant and CR 701.54c: a live `CeRecord` plus a live non-Ring
/// link record keeps `ring_active` true as the O(1) pre-gate, yet
/// `has_combat_damage` must stay false for `DeclareAttacker`, `DeclareBlocker`
/// and combat `DamageDealt` to a seat until a live Ring emblem exists in the
/// command zone.
#[test]
fn non_ring_ce_and_link_stay_on_quiet_path_until_ring_emblem_exists() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);

    let attacker = create_obj(&mut g, &mut d, 0, zone::battlefield(4), 0);
    let blocker = create_obj(&mut g, &mut d, 1, zone::battlefield(4), 1);
    add_ce(&mut g, &mut d, 0);
    add_link(&mut g, &mut d, attacker, NON_RING_LINK, 1);

    let attack = Event::new(K::DeclareAttacker, 0)
        .with_seat(0)
        .with_a(attacker)
        .with_b(1);
    let damage = Event::new(K::DamageDealt, 0)
        .with_a(attacker)
        .with_b(1)
        .with_c(2)
        .with_flags(COMBAT_FLAG);
    let block = Event::new(K::DeclareBlocker, 0)
        .with_a(blocker)
        .with_b(attacker);
    let batch = [attack, damage];

    let armed = gx_alloc::check::arm();
    assert!(
        ring_active(&mut *g),
        "O(1) pre-gate sees live ce and link records"
    );
    assert!(
        !has_combat_damage(&mut *g, &batch),
        "non-Ring ce + link must not leave the quiet path for combat events"
    );
    assert!(
        !has_combat_damage(&mut *g, &[block]),
        "non-Ring ce + link must not leave the quiet path for DeclareBlocker"
    );
    assert_eq!(armed.disarm(), 0);

    // Control: a seat's `ring_level` fact makes has_combat_damage return true
    // for combat rows (CR 701.54c).
    let ev = Event::new(K::Designate, 0)
        .with_seat(0)
        .with_c(u32::from(gx_state::facts::id::RING_LEVEL) | 1 << 8);
    let mut log = ();
    emit::<NoJournal, (), St>(&mut g, &mut d, &mut log, &ev, &[]).unwrap();

    let armed = gx_alloc::check::arm();
    assert!(
        has_combat_damage(&mut *g, &batch),
        "live Ring emblem in command zone enables combat check (CR 701.54c)"
    );
    assert!(
        has_combat_damage(&mut *g, &[attack]),
        "live Ring emblem matches DeclareAttacker"
    );
    assert!(
        has_combat_damage(&mut *g, &[block]),
        "live Ring emblem matches DeclareBlocker"
    );
    assert!(
        has_combat_damage(&mut *g, &[damage]),
        "live Ring emblem matches combat DamageDealt to a seat"
    );
    let tap = Event::new(K::Tap, 0).with_a(attacker);
    assert!(
        !has_combat_damage(&mut *g, &[tap]),
        "non-combat batch stays false even with a live Ring emblem"
    );
    assert_eq!(armed.disarm(), 0);
}
