//! `TriggerPut` (CR 603.3) names only a triggered ability's stack object:
//! an activated ability's slot is refused with the store unchanged, and a
//! good put reports the slot it wrote as touched (D17).
//! Every emit runs armed with zero allocations.

gx_alloc::install!();

use gx_state::event::emit::{
    NO_LKI, TRIG_RECORD_WORDS, bytes_to_words, pend, pending_to_bytes, pflag, trig_put,
};
use gx_state::event::push_ability::ACTIVATED_FLAG;
use gx_state::event::{EmitError, Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::store::d08_triggers::{Pending, TrigMark};
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;

fn em(g: &mut St, d: &mut Dv, ev: Event, p: &[u16]) -> Result<ObjRef, EmitError> {
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, p)
}

fn game() -> (Box<St>, Box<Dv>) {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    for i in 0..8u32 {
        let ev = Event::zone_move(
            0,
            i,
            pack_dest(zone::battlefield(4), Pos::Bottom),
            Cause::Create,
        )
        .with_b(100 + i);
        em(&mut g, &mut d, ev, &[]).unwrap();
    }
    (g, d)
}

/// One pending row (row 0), no LKI.
fn pend_row(g: &mut St, d: &mut Dv) {
    pend_seat(g, d, 0);
}

/// One pending row in the lowest free row, no LKI, its player subject
/// `reserve` byte 0 (seat + 1, 0 none; D-M5).
fn pend_seat(g: &mut St, d: &mut Dv, reserve: u16) {
    let p = Pending {
        source: 5,
        subject: 6,
        ability: 1,
        source_lki: NO_LKI,
        subject_lki: NO_LKI,
        reserve,
        ..Pending::ZERO
    };
    let mut w = [0u16; TRIG_RECORD_WORDS];
    assert!(bytes_to_words(&pending_to_bytes(&p), &mut w));
    let ev = Event::new(K::TriggerPend, 1).with_a(0).with_cause(0);
    em(g, d, ev, &w).unwrap();
}

/// One pending row (row 0) of a batch trigger: a group of one live member
/// and no LKI (`group_at != 0`, CR 603.2c; `08-pending.toml`).
fn pend_group(g: &mut St, d: &mut Dv) {
    let p = Pending {
        source: 5,
        subject: 6,
        ability: 1,
        source_lki: NO_LKI,
        subject_lki: NO_LKI,
        ..Pending::ZERO
    };
    let mut w = [0u16; 256];
    assert!(bytes_to_words(&pending_to_bytes(&p), &mut w));
    let member = g.obj(0).expect("live").to_u32();
    w[TRIG_RECORD_WORDS] = 1;
    w[TRIG_RECORD_WORDS + 1] = member as u16;
    w[TRIG_RECORD_WORDS + 2] = (member >> 16) as u16;
    let ev = Event::new(K::TriggerPend, 1).with_cause(pend::GROUP);
    em(g, d, ev, &w[..TRIG_RECORD_WORDS + 3]).unwrap();
}

/// One pending row (the lowest free) of an amount-only trigger: no LKI page
/// and no player subject, `amount` the event's number (08-pending.toml).
fn pend_amount(g: &mut St, d: &mut Dv, amount: u16) {
    let p = Pending {
        source: 5,
        subject: 6,
        ability: 1,
        amount,
        source_lki: NO_LKI,
        subject_lki: NO_LKI,
        ..Pending::ZERO
    };
    let mut w = [0u16; TRIG_RECORD_WORDS];
    assert!(bytes_to_words(&pending_to_bytes(&p), &mut w));
    em(g, d, Event::new(K::TriggerPend, 1), &w).unwrap();
}

fn push(activated: bool) -> Event {
    Event::new(K::PushAbility, 1)
        .with_seat(1)
        .with_a(20)
        .with_b(5)
        .with_c(1)
        .with_flags(if activated { ACTIVATED_FLAG } else { 0 })
}

fn put(obj: ObjRef) -> Event {
    put_row(obj, 0)
}

fn put_row(obj: ObjRef, row: u32) -> Event {
    Event::new(K::TriggerPut, 1)
        .with_a(obj.to_u32())
        .with_c(row)
        .with_cause(trig_put::PUT)
}

/// D17: an activated ability's object holds no LKI references, so a put
/// that names it is a bad operand and writes nothing.
#[test]
fn a_put_naming_an_activated_ability_is_refused() {
    let (mut g, mut d) = game();
    pend_row(&mut g, &mut d);
    let obj = em(&mut g, &mut d, push(true), &[]).unwrap();
    let (g0, d0) = (Box::new(*g), Box::new(*d));
    let armed = gx_alloc::check::arm();
    let r = em(&mut g, &mut d, put(obj), &[]);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(r, Err(EmitError::BadOperand(K::TriggerPut)));
    assert!(*g == *g0, "the store is unchanged");
    assert!(*d == *d0, "the derived store is unchanged");
}

/// D17, D-M5: an ability whose subject is a player (its facts word's
/// `REF_SEAT`, D-ARCH1) was put once; a second put onto it is a bad operand
/// and writes nothing (no LKI reference lands in the seat field, CR 603.3).
#[test]
fn a_second_put_onto_a_player_subject_ability_is_refused() {
    let (mut g, mut d) = game();
    pend_seat(&mut g, &mut d, 3);
    pend_seat(&mut g, &mut d, 0);
    let obj = em(&mut g, &mut d, push(false), &[]).unwrap();
    em(&mut g, &mut d, put_row(obj, 0), &[]).unwrap();
    let sl = &g.slots[obj.slot as usize];
    assert_eq!(
        gx_state::facts::get(g.facts[obj.slot as usize], gx_state::facts::REF_SEAT),
        3,
        "seat 2 + 1"
    );
    assert_eq!(sl.cast_x, 0, "no LKI row");
    let (g0, d0) = (Box::new(*g), Box::new(*d));
    let armed = gx_alloc::check::arm();
    let r = em(&mut g, &mut d, put_row(obj, 1), &[]);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(r, Err(EmitError::BadOperand(K::TriggerPut)));
    assert!(*g == *g0, "the store is unchanged");
    assert!(*d == *d0, "the derived store is unchanged");
}

/// #1375 item 16: a first `TriggerPut(PUT)` that populates a stack ability
/// from a batch trigger (`group_at != 0`, CR 603.2c) leaves both LKI fields
/// zero and sets only `choice_at`, so the second put onto that ability must
/// be refused too (D17, CR 603.3).
#[test]
fn a_second_put_onto_a_batch_populated_ability_is_refused() {
    let (mut g, mut d) = game();
    pend_group(&mut g, &mut d);
    pend_seat(&mut g, &mut d, 0);
    let obj = em(&mut g, &mut d, push(false), &[]).unwrap();
    em(&mut g, &mut d, put_row(obj, 0), &[]).unwrap();
    let sl = g.slots[obj.slot as usize];
    assert_ne!(sl.choice_at, 0, "the batch ran into the ability");
    assert_eq!(sl.cast_flags, 0, "no LKI field and no seat");
    assert_eq!(sl.counters_1, 0, "no event amount");
    let (g0, d0) = (Box::new(*g), Box::new(*d));
    let armed = gx_alloc::check::arm();
    let r = em(&mut g, &mut d, put_row(obj, 1), &[]);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(r, Err(EmitError::BadOperand(K::TriggerPut)));
    assert!(*g == *g0, "the store is unchanged");
    assert!(*d == *d0, "the derived store is unchanged");
}

/// #1375 item 16: likewise for an amount-only trigger (`amount != 0`), whose
/// put writes only the ability's `counters_1` ("Event words", 08).
#[test]
fn a_second_put_onto_an_amount_populated_ability_is_refused() {
    let (mut g, mut d) = game();
    pend_amount(&mut g, &mut d, 5);
    pend_amount(&mut g, &mut d, 3);
    let obj = em(&mut g, &mut d, push(false), &[]).unwrap();
    em(&mut g, &mut d, put_row(obj, 0), &[]).unwrap();
    let sl = g.slots[obj.slot as usize];
    assert_eq!(sl.counters_1, 5, "the event amount");
    assert_eq!(sl.cast_flags, 0, "no LKI field and no seat");
    let (g0, d0) = (Box::new(*g), Box::new(*d));
    let armed = gx_alloc::check::arm();
    let r = em(&mut g, &mut d, put_row(obj, 1), &[]);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(r, Err(EmitError::BadOperand(K::TriggerPut)));
    assert!(*g == *g0, "the store is unchanged");
    assert!(*d == *d0, "the derived store is unchanged");
}

/// A good put dirties the stack object's slot (`Touched.slot`): the facets
/// the put writes are marked on it in a fresh derived store.
#[test]
fn a_good_put_touches_the_stack_objects_slot() {
    let (mut g, mut d) = game();
    pend_row(&mut g, &mut d);
    let obj = em(&mut g, &mut d, push(false), &[]).unwrap();
    let mut fresh = Box::new(Dv::ZERO);
    assert_eq!(
        gx_state::event::EmitDerived::regions(&mut *fresh).dirty_slot(obj.slot as usize),
        0
    );
    let armed = gx_alloc::check::arm();
    em(&mut g, &mut fresh, put(obj), &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_ne!(
        gx_state::event::EmitDerived::regions(&mut *fresh).dirty_slot(obj.slot as usize),
        0
    );
}

/// The mark lookup reads the used rows only. Rows 0 and 79 (the last of 80) are
/// used and the middle is free; dropping a state trigger whose record is
/// the last row finds it there and frees it (CR 603.8).
#[test]
fn a_mark_lookup_finds_a_row_past_a_free_run() {
    let (mut g, mut d) = game();
    const LAST: usize = 79;
    assert_eq!(g.trig_records.len(), LAST + 1);
    let mark = |source: u32| {
        let mut m = TrigMark {
            source,
            ability: 1,
            ..TrigMark::ZERO
        };
        m.set_on_stack(1);
        m
    };
    g.trig_records[0] = mark(9);
    g.trig_free[0] &= !1;
    g.trig_records[LAST] = mark(5);
    g.trig_free[LAST / 32] &= !(1 << (LAST % 32));
    let p = Pending {
        source: 5,
        subject: 6,
        ability: 1,
        flags: pflag::STATE,
        source_lki: NO_LKI,
        subject_lki: NO_LKI,
        ..Pending::ZERO
    };
    let mut w = [0u16; TRIG_RECORD_WORDS];
    assert!(bytes_to_words(&pending_to_bytes(&p), &mut w));
    em(&mut g, &mut d, Event::new(K::TriggerPend, 1).with_a(0), &w).unwrap();
    let drop = Event::new(K::TriggerPut, 1)
        .with_c(0)
        .with_cause(trig_put::DROP);
    let armed = gx_alloc::check::arm();
    em(&mut g, &mut d, drop, &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_ne!(
        g.trig_free[LAST / 32] & (1 << (LAST % 32)),
        0,
        "the last row freed"
    );
    assert_eq!(g.trig_free[0] & 1, 0, "row 0 untouched");
    assert_eq!(g.trig_records[0].on_stack(), 1);
}
