//! `SeatLeaves` fold validation (CR 104.3a, 800.4a; #423): cause 0 (lose) and
//! cause 1 (concede) are accepted; any other cause is refused without writing
//! the store; a one-bit mask leaves exactly that seat.

gx_alloc::install!();

use gx_state::event::emit::leave_cause;
use gx_state::event::{EmitError, Event, EventKind as K, emit, open_mark, rollback};
use gx_state::journal::{NoJournal, Undo};
use gx_state::store::{ObjRef, n4};
use gx_state::zone;

type St = n4::Store;
type Dv = n4::Derived;

fn em(g: &mut St, d: &mut Dv, ev: Event) -> Result<ObjRef, EmitError> {
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[])
}

/// Cause 2 (unknown leave cause) is refused with `BadOperand` and writes nothing.
#[test]
fn fold_refuses_cause_two() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    g.seats[2].flags |= zone::DREW_EMPTY;
    let before = Box::new(*g);
    let armed = gx_alloc::check::arm();
    let res = em(
        &mut g,
        &mut d,
        Event::new(K::SeatLeaves, 1).with_b(1 << 2).with_cause(2),
    );
    assert_eq!(armed.disarm(), 0);
    assert_eq!(res, Err(EmitError::BadOperand(K::SeatLeaves)));
    assert!(*g == *before, "rejected emit writes nothing");
}

/// A one-bit mask with cause 0 (lose) or cause 1 (concede) leaves exactly that
/// seat, clears its drew-from-empty flag, and rolls back cleanly.
#[test]
fn one_bit_mask_leaves_exactly_that_seat() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    g.seats[1].flags |= zone::DREW_EMPTY;
    g.seats[2].flags |= zone::DREW_EMPTY;
    let before = Box::new(*g);
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let armed = gx_alloc::check::arm();
    emit::<Undo, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &Event::new(K::SeatLeaves, 1)
            .with_b(1 << 2)
            .with_cause(leave_cause::LOSE),
        &[],
    )
    .unwrap();
    assert_eq!(g.header.seat_fields[4], 1 << 2);
    assert_eq!(g.seats[2].flags & zone::DREW_EMPTY, 0);
    assert_ne!(g.seats[1].flags & zone::DREW_EMPTY, 0);
    emit::<Undo, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &Event::new(K::SeatLeaves, 2)
            .with_b(1 << 1)
            .with_cause(leave_cause::CONCEDE),
        &[],
    )
    .unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(g.header.seat_fields[4], (1 << 1) | (1 << 2));
    assert_eq!(g.seats[1].flags & zone::DREW_EMPTY, 0);
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert!(*g == *before);
}
