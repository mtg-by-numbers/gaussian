//! fx11-leave (#501, REVIEW-485 F1): a copy of a triggered ability on the
//! stack takes its own reference to each LKI row its original holds (CR
//! 707.10, D17). The reference count is a `u8`: a copy that would raise it
//! past the count the other holders may reach is refused with a capacity
//! error before anything is journalled or written, so the count never
//! sticks and no `PopStack` frees a row another holder still names.
//! Design: docs/hld/11-copy-faces.md "Copying a spell",
//! 08-triggers.md (LKI rows). Every emit runs armed with zero allocations.

gx_alloc::install!();

use gx_state::event::emit::{
    NO_LKI, TRIG_LKI_WORDS, TRIG_RECORD_WORDS, bytes_to_words, pend, pending_to_bytes, trig_put,
};
use gx_state::event::{EmitError, Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::store::d08_triggers::Pending;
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

fn used(g: &St, row: u16) -> bool {
    let k = row as usize;
    g.lki_free[k / 32] & (1 << (k % 32)) == 0
}

/// A dies trigger of source 5 pended with a subject LKI row, pushed and
/// put on the stack in slot 20 (the object holds the row); returns the
/// ability object and the row.
fn trigger_on_stack(g: &mut St, d: &mut Dv) -> (ObjRef, u16) {
    let p = Pending {
        source: 5,
        subject: 6,
        ability: 1,
        source_lki: NO_LKI,
        subject_lki: NO_LKI,
        ..Pending::ZERO
    };
    let mut w = [0u16; TRIG_RECORD_WORDS + TRIG_LKI_WORDS];
    assert!(bytes_to_words(&pending_to_bytes(&p), &mut w));
    w[TRIG_RECORD_WORDS..].fill(9);
    let ev = Event::new(K::TriggerPend, 1)
        .with_a(0)
        .with_cause(pend::SUBJECT_LKI);
    em(g, d, ev, &w).unwrap();
    let row = g.pending[0].subject_lki;
    assert_ne!(row, NO_LKI);
    let push = Event::new(K::PushAbility, 1)
        .with_seat(1)
        .with_a(20)
        .with_b(5)
        .with_c(1);
    let obj = em(g, d, push, &[]).unwrap();
    let put = Event::new(K::TriggerPut, 1)
        .with_a(obj.to_u32())
        .with_c(0)
        .with_cause(trig_put::PUT);
    em(g, d, put, &[]).unwrap();
    assert!(used(g, row), "the ability holds the row");
    (obj, row)
}

fn copy_into(slot: u32, obj: ObjRef) -> Event {
    Event::new(K::CopyStack, 1)
        .with_seat(1)
        .with_a(slot)
        .with_b(obj.to_u32())
}

fn pop(obj: ObjRef) -> Event {
    Event::new(K::PopStack, 1)
        .with_a(obj.to_u32())
        .with_cause(Cause::Resolve as u8)
}

/// CR 707.10, D17 (#501): copies of one triggered ability are made until
/// the copy that would overflow its LKI row's count. That copy is refused
/// with a capacity error and the store is byte-equal to before it; every
/// holder then leaves the stack, and the row stays in use until the last
/// one, which frees it. Before the fix the count stuck at 255 and the row
/// was freed while a holder was still on the stack.
#[test]
fn a_copy_past_the_lki_count_is_refused_and_the_row_outlives_every_holder() {
    let (mut g, mut d) = game();
    let (obj, row) = trigger_on_stack(&mut g, &mut d);
    let armed = gx_alloc::check::arm();
    let mut copies = [ObjRef::NONE; 300];
    let mut n = 0;
    let mut refused = None;
    for (k, c) in copies.iter_mut().enumerate() {
        let before = *g;
        match em(&mut g, &mut d, copy_into(21 + k as u32, obj), &[]) {
            Ok(o) => {
                *c = o;
                n += 1;
            }
            Err(e) => {
                assert!(*g == before, "a refused copy writes nothing");
                refused = Some(e);
                break;
            }
        }
    }
    assert_eq!(armed.disarm(), 0);
    assert!(
        matches!(refused, Some(EmitError::Capacity(_))),
        "the copy past the count is refused: {refused:?} after {n} copies"
    );
    let refs = usize::from(g.lki[row as usize].refs);
    assert_eq!(refs, n + 1, "one reference per holder");
    let armed = gx_alloc::check::arm();
    for c in &copies[..n] {
        em(&mut g, &mut d, pop(*c), &[]).unwrap();
        assert!(used(&g, row), "the original still holds the row");
    }
    em(&mut g, &mut d, pop(obj), &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!(!used(&g, row), "the last holder frees it");
}
