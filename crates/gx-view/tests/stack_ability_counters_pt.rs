//! #1425 item 5 (CR 122.1): a triggered stack ability storing its event amount
//! in `counters_1` (e.g. `257` with low byte `PLUS_ONE`, or `258` with low byte
//! `MINUS_ONE`) must return `0` from `counters_in` and leave Layer 7c `ChEntry`
//! P/T unchanged.

gx_alloc::install!();

use gx_state::event::emit::{
    NO_LKI, TRIG_RECORD_WORDS, bytes_to_words, pending_to_bytes, trig_put,
};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, d08_triggers::Pending, n4};
use gx_view::chars;
use gx_view::derive::{Buffer, NoProgram};
use gx_view::sba_cand::counter::{self, counters_in};

type St = n4::Store;
type Dv = n4::Derived;

fn em(g: &mut St, d: &mut Dv, ev: Event, p: &[u16]) -> ObjRef {
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, p).expect("setup emits")
}

fn triggered_ability(amount: u16) -> (Box<St>, Box<Dv>, ObjRef) {
    let mut g = Box::new(St::EMPTY);
    g.header.seat_fields[0] = 4;
    let mut d = Box::new(Dv::ZERO);
    let p = Pending {
        source: 5,
        subject: 6,
        ability: 1,
        source_lki: NO_LKI,
        subject_lki: NO_LKI,
        amount,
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
    (g, d, ab)
}

#[test]
fn stack_ability_event_amount_does_not_affect_counters_in_or_layer_7c_pt() {
    let mut scratch = Box::new(Scratch::ZERO);
    for (amount, kind) in [(257u16, counter::PLUS_ONE), (258u16, counter::MINUS_ONE)] {
        let (g, mut d, ab) = triggered_ability(amount);
        let armed = gx_alloc::check::arm();
        let si = usize::from(ab.slot);
        assert_eq!(g.slots[si].counters_1, u32::from(amount));
        assert_eq!(
            counters_in(&g.counter_spill, &g.slots[si], kind),
            0,
            "stack ability event amount {amount} must not decode as counter kind {kind}"
        );
        chars::pull(&*g, &mut *d, &NoProgram, &mut *scratch).expect("chars pull");
        let ch = chars::get(&d.view(), si).expect("stack ability chars entry");
        assert_eq!(
            (ch.power, ch.toughness),
            (0, 0),
            "Layer 7c must not mutate P/T for stack ability with counters_1={amount}"
        );
        assert_eq!(armed.disarm(), 0);
    }
}
