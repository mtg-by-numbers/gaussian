//! #1425 item 5 (CR 122.1): `fold_counters` refuses `AddCounters` and
//! `RemoveCounters` targeting a pushed stack ability (`stack_source != 0`)
//! with `EmitError::BadOperand`.

gx_alloc::install!();

use gx_state::event::emit::{
    EmitError, NO_LKI, TRIG_RECORD_WORDS, bytes_to_words, pending_to_bytes, trig_put,
};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::store::d08_triggers::Pending;
use gx_state::store::{ObjRef, n4};
use gx_state::zone;

type St = n4::Store;
type Dv = n4::Derived;

fn em(g: &mut St, d: &mut Dv, ev: Event, p: &[u16]) -> ObjRef {
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, p).expect("setup emits")
}

#[test]
fn emit_counters_on_stack_ability_returns_bad_operand() {
    let mut g = Box::new(St::EMPTY);
    g.header.seat_fields[0] = 4;
    let mut d = Box::new(Dv::ZERO);

    let p = Pending {
        source: 5,
        subject: 6,
        ability: 1,
        source_lki: NO_LKI,
        subject_lki: NO_LKI,
        amount: 257,
        ..Pending::ZERO
    };
    let mut w = [0u16; TRIG_RECORD_WORDS];
    assert!(bytes_to_words(&pending_to_bytes(&p), &mut w));
    em(
        &mut g,
        &mut d,
        Event::new(K::TriggerPend, 1).with_a(0).with_cause(0),
        &w,
    );
    let ab = em(
        &mut g,
        &mut d,
        Event::new(K::PushAbility, 1)
            .with_seat(1)
            .with_a(20)
            .with_b(5)
            .with_c(1),
        &[],
    );
    em(
        &mut g,
        &mut d,
        Event::new(K::TriggerPut, 1)
            .with_a(ab.to_u32())
            .with_c(0)
            .with_cause(trig_put::PUT),
        &[],
    );

    let armed = gx_alloc::check::arm();
    let add = Event::new(K::AddCounters, 2)
        .with_a(ab.to_u32())
        .with_c(1 | (2 << 8));
    let rem = Event::new(K::RemoveCounters, 2)
        .with_a(ab.to_u32())
        .with_c(1 | (1 << 8));
    assert_eq!(
        emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &add, &[]),
        Err(EmitError::BadOperand(K::AddCounters))
    );
    assert_eq!(
        emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &rem, &[]),
        Err(EmitError::BadOperand(K::RemoveCounters))
    );
    let si = usize::from(ab.slot);
    assert_eq!(g.slots[si].counters_1, 257);
    assert_eq!(g.slots[si].spill, zone::END);
    assert_eq!(armed.disarm(), 0);
}
