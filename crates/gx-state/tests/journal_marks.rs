//! The mark buffer and undo marks: push, open, close, rollback to byte-equal
//! bytes, keep records, and capacity stalls (docs/hld/03-events-journal.md
//! "Undo marks", "Data"; docs/hld/01-store-identity-zones.md "Byte ledger";
//! D6; CR 734.1).

gx_alloc::install!();

use gx_state::event::{Event, EventKind};
use gx_state::journal::{
    Capacity, CapacityExceeded, Flat, Full, Journal, MARK_BUFFER_BYTES, MAX_MARKS, Mark,
    MarkBuffer, MarkError, MarkState, Mode, NoJournal, Undo, UndoRec, region,
};

const STRIDE: usize = 64;

/// A toy region of eight 64-byte records, standing in for store slots.
fn region_bytes() -> [u8; 8 * STRIDE] {
    let mut r = [0u8; 8 * STRIDE];
    for (i, b) in r.iter_mut().enumerate() {
        *b = (i * 7 + 3) as u8;
    }
    r
}

/// Writes `new` at (target, offset) after pushing the prior bytes: what `Journal::before` will do.
fn write<const L: usize>(
    buf: &mut MarkBuffer<L>,
    reg: &mut [u8],
    ev: u16,
    target: u16,
    offset: u16,
    new: &[u8],
) -> Result<bool, CapacityExceeded> {
    let at = target as usize * STRIDE + offset as usize;
    let rec = UndoRec {
        region: region::SLOT,
        len: 0,
        target,
        offset,
        event: ev,
    };
    let kept = buf.push(rec, &reg[at..at + new.len()])?;
    reg[at..at + new.len()].copy_from_slice(new);
    Ok(kept)
}

fn state(top: u16) -> MarkState {
    MarkState {
        top,
        used: top + 8,
        depth: 2,
        cflags: 1,
        decision: [9, 8, 7, 6, 5, 4, 3, 2],
    }
}

/// The records are the ledger's sizes: a 24-byte mark (u32 `buffer_at`), an
/// 8-byte header, and the four-seat 45,504-byte buffer plus four marks (01
/// "Byte ledger", D8).
#[test]
fn records_have_ledger_sizes() {
    let armed = gx_alloc::check::arm();
    assert_eq!(core::mem::size_of::<Mark>(), 24);
    assert_eq!(core::mem::size_of::<UndoRec>(), 8);
    assert_eq!(
        core::mem::size_of::<MarkBuffer>(),
        MARK_BUFFER_BYTES + MAX_MARKS * 24
    );
    assert_eq!(core::mem::size_of::<MarkBuffer>(), 45_600);
    assert_eq!(MarkBuffer::<MARK_BUFFER_BYTES>::ZERO, MarkBuffer::default());
    assert_eq!(armed.disarm(), 0);
}

/// The journal modes are types; only `Full` records every event (03 mode table, D17).
#[test]
fn journal_modes_are_type_parameters() {
    let armed = gx_alloc::check::arm();
    fn mode<J: Journal>() -> (Mode, bool, bool) {
        (J::MODE, J::CALLER_MARKS, J::RECORDS_EVENTS)
    }
    assert_eq!(mode::<NoJournal>(), (Mode::NoJournal, false, false));
    assert_eq!(mode::<Undo>(), (Mode::Undo, true, false));
    assert_eq!(mode::<Full>(), (Mode::Full, true, true));
    assert_eq!(armed.disarm(), 0);
}

/// With no mark open nothing is kept: one branch per event (03 mode table).
#[test]
fn push_without_a_mark_keeps_nothing() {
    let armed = gx_alloc::check::arm();
    let mut buf = MarkBuffer::<MARK_BUFFER_BYTES>::ZERO;
    let mut reg = region_bytes();
    assert!(!buf.is_open());
    assert_eq!(write(&mut buf, &mut reg, 0, 1, 4, &[1, 2, 3]), Ok(false));
    assert_eq!(buf, MarkBuffer::ZERO);
    assert_eq!(armed.disarm(), 0);
}

/// Push, then roll back: the region and the buffer are byte-equal to their
/// state at the mark, and the mark's control header and decision record come
/// back (CR 734.1; D6; 03 "Invariants": rollback gives a byte-identical store).
#[test]
fn rollback_restores_byte_equal_bytes() {
    let armed = gx_alloc::check::arm();
    let mut buf = MarkBuffer::<MARK_BUFFER_BYTES>::ZERO;
    let mut reg = region_bytes();
    let at_mark = (reg, buf);
    let h = buf.open(state(40)).unwrap();
    let buf_at_open = buf;
    // Overlapping writes to the same bytes: the oldest prior bytes must win.
    write(&mut buf, &mut reg, 0, 2, 0, &[0xaa; 24]).unwrap();
    write(&mut buf, &mut reg, 1, 2, 8, &[0xbb; 16]).unwrap();
    write(&mut buf, &mut reg, 2, 7, 60, &[1, 2, 3, 4]).unwrap();
    for e in 3..40u16 {
        write(&mut buf, &mut reg, e, e % 8, (e * 3) % 50, &[e as u8; 9]).unwrap();
    }
    assert_ne!(reg, at_mark.0);
    let mut keeps = [Event::ZERO; 4];
    let (st, n) = buf
        .rollback(
            h,
            &mut Flat {
                bytes: &mut reg,
                stride: STRIDE,
            },
            &mut keeps,
        )
        .unwrap();
    assert_eq!(n, 0);
    assert_eq!(st, state(40));
    assert_eq!(reg, at_mark.0);
    assert_eq!(buf, at_mark.1);
    assert_ne!(buf, buf_at_open);
    assert!(!buf.is_open());
    assert_eq!(
        buf.rollback(
            h,
            &mut Flat {
                bytes: &mut reg,
                stride: STRIDE
            },
            &mut keeps
        ),
        Err(MarkError::NoMark)
    );
    assert_eq!(armed.disarm(), 0);
}

/// More records than one 64-offset walk chunk still roll back newest first.
#[test]
fn rollback_of_many_records_is_byte_equal() {
    let armed = gx_alloc::check::arm();
    let mut buf = MarkBuffer::<MARK_BUFFER_BYTES>::ZERO;
    let mut reg = region_bytes();
    let before = reg;
    let h = buf.open(state(0)).unwrap();
    for e in 0..250u16 {
        write(
            &mut buf,
            &mut reg,
            e,
            e % 3,
            e % 5,
            &[e as u8, (e >> 8) as u8],
        )
        .unwrap();
    }
    assert_eq!(buf.head(), 250 * 16);
    buf.rollback(
        h,
        &mut Flat {
            bytes: &mut reg,
            stride: STRIDE,
        },
        &mut [],
    )
    .unwrap();
    assert_eq!(reg, before);
    assert_eq!(buf, MarkBuffer::ZERO);
    assert_eq!(armed.disarm(), 0);
}

/// Nested marks: closing the inner mark keeps its records for the outer one;
/// rolling back the outer restores everything since it; closing the last mark
/// empties the buffer (03 "Undo marks").
#[test]
fn nested_marks_close_and_roll_back() {
    let armed = gx_alloc::check::arm();
    let mut buf = MarkBuffer::<MARK_BUFFER_BYTES>::ZERO;
    let mut reg = region_bytes();
    let before = reg;
    let outer = buf.open(state(10)).unwrap();
    write(&mut buf, &mut reg, 0, 0, 0, &[1; 8]).unwrap();
    let inner = buf.open(state(20)).unwrap();
    write(&mut buf, &mut reg, 1, 0, 4, &[2; 8]).unwrap();
    assert_eq!(buf.close(outer), Err(MarkError::NotNewest));
    buf.close(inner).unwrap();
    assert_eq!(buf.open_marks(), 1);
    assert_eq!(buf.head(), 32);
    let (st, _) = buf
        .rollback(
            outer,
            &mut Flat {
                bytes: &mut reg,
                stride: STRIDE,
            },
            &mut [],
        )
        .unwrap();
    assert_eq!(st.top, 10);
    assert_eq!(reg, before);

    // Rolling back an older mark closes every newer one.
    let a = buf.open(state(1)).unwrap();
    let _b = buf.open(state(2)).unwrap();
    write(&mut buf, &mut reg, 0, 3, 0, &[5; 3]).unwrap();
    buf.rollback(
        a,
        &mut Flat {
            bytes: &mut reg,
            stride: STRIDE,
        },
        &mut [],
    )
    .unwrap();
    assert_eq!((buf.open_marks(), buf.head()), (0, 0));
    assert_eq!(reg, before);

    let c = buf.open(state(3)).unwrap();
    write(&mut buf, &mut reg, 0, 3, 0, &[6; 3]).unwrap();
    buf.close(c).unwrap();
    assert_eq!(buf, MarkBuffer::ZERO);
    assert_eq!(armed.disarm(), 0);
}

/// Keep records hold events rollback may not reverse; rollback skips them while
/// restoring bytes and hands them back in order to re-emit (CR 734.1).
#[test]
fn keep_records_come_back_in_order() {
    let armed = gx_alloc::check::arm();
    let mut buf = MarkBuffer::<MARK_BUFFER_BYTES>::ZERO;
    let mut reg = region_bytes();
    let before = reg;
    let h = buf.open(state(0)).unwrap();
    write(&mut buf, &mut reg, 0, 1, 0, &[7; 5]).unwrap();
    let shuffle = Event::new(EventKind::Shuffle, 3).with_seat(1);
    let moved = Event::zone_move(3, 42, 9, gx_state::zone::Cause::Effect);
    assert_eq!(buf.push_keep(1, &[shuffle, moved]), Ok(true));
    write(&mut buf, &mut reg, 2, 1, 2, &[8; 5]).unwrap();
    let reveal = Event::new(EventKind::Reveal, 4);
    buf.push_keep(3, &[reveal]).unwrap();

    let mut short = [Event::ZERO; 2];
    let r = buf.rollback(
        h,
        &mut Flat {
            bytes: &mut reg,
            stride: STRIDE,
        },
        &mut short,
    );
    assert_eq!(
        r,
        Err(MarkError::Capacity(CapacityExceeded {
            what: Capacity::KeepOut,
            need: 3,
            free: 2
        }))
    );
    assert!(buf.is_open(), "a refused rollback changes nothing");

    let mut keeps = [Event::ZERO; 4];
    let (_, n) = buf
        .rollback(
            h,
            &mut Flat {
                bytes: &mut reg,
                stride: STRIDE,
            },
            &mut keeps,
        )
        .unwrap();
    assert_eq!(n, 3);
    assert_eq!(&keeps[..3], &[shuffle, moved, reveal]);
    assert_eq!(reg, before);
    assert_eq!(buf, MarkBuffer::ZERO);
    assert_eq!(armed.disarm(), 0);
}

/// Overflow is a capacity stall: `CapacityExceeded{undo}`, nothing written,
/// no panic, and rollback still restores what was kept (D6; 03 "Failure modes").
#[test]
fn overflow_is_reported_not_panicked() {
    let armed = gx_alloc::check::arm();
    let mut buf = MarkBuffer::<64>::ZERO; // 56 record bytes
    assert_eq!(MarkBuffer::<64>::CAPACITY, 56);
    let mut reg = region_bytes();
    let before = reg;
    let h = buf.open(state(0)).unwrap();
    write(&mut buf, &mut reg, 0, 0, 0, &[1; 16]).unwrap(); // 24 bytes
    write(&mut buf, &mut reg, 1, 1, 0, &[2; 16]).unwrap(); // 48 bytes
    let snapshot = buf;
    let err = write(&mut buf, &mut reg, 2, 2, 0, &[3; 1]).unwrap_err();
    assert_eq!(
        err,
        CapacityExceeded {
            what: Capacity::Undo,
            need: 16,
            free: 8
        }
    );
    assert_eq!(buf, snapshot);
    assert_eq!(
        buf.push_keep(3, &[Event::ZERO]).unwrap_err().what,
        Capacity::Undo
    );
    let rec = UndoRec {
        region: region::SLOT,
        len: 0,
        target: 0,
        offset: 0,
        event: 4,
    };
    assert_eq!(buf.push(rec, &[0; 256]).unwrap_err().what, Capacity::Record);
    buf.rollback(
        h,
        &mut Flat {
            bytes: &mut reg,
            stride: STRIDE,
        },
        &mut [],
    )
    .unwrap();
    assert_eq!(reg, before);

    // A fifth mark is a capacity stall too.
    let mut marks = MarkBuffer::<MARK_BUFFER_BYTES>::ZERO;
    for i in 0..MAX_MARKS {
        marks.open(state(i as u16)).unwrap();
    }
    assert_eq!(
        marks.open(state(9)),
        Err(CapacityExceeded {
            what: Capacity::Marks,
            need: 1,
            free: 0
        })
    );
    assert_eq!(armed.disarm(), 0);
}

/// A fork taken with a mark open carries it: either copy rolls back byte-equal (D6).
#[test]
fn a_fork_carries_the_open_mark() {
    let armed = gx_alloc::check::arm();
    let mut buf = MarkBuffer::<MARK_BUFFER_BYTES>::ZERO;
    let mut reg = region_bytes();
    let before = reg;
    let h = buf.open(state(5)).unwrap();
    write(&mut buf, &mut reg, 0, 4, 4, &[0xee; 12]).unwrap();
    let (mut fork_buf, mut fork_reg) = (buf, reg);
    write(&mut fork_buf, &mut fork_reg, 1, 5, 0, &[0xdd; 30]).unwrap();
    fork_buf
        .rollback(
            h,
            &mut Flat {
                bytes: &mut fork_reg,
                stride: STRIDE,
            },
            &mut [],
        )
        .unwrap();
    assert_eq!(fork_reg, before);
    buf.rollback(
        h,
        &mut Flat {
            bytes: &mut reg,
            stride: STRIDE,
        },
        &mut [],
    )
    .unwrap();
    assert_eq!(reg, before);
    assert_eq!(fork_buf, buf);
    assert_eq!(armed.disarm(), 0);
}

/// A caller `Undo` mark over an open game mark defers closing the older mark
/// and restores it byte-for-byte on rollback.
#[test]
fn caller_over_mark_defers_older_game_close_and_restores_on_rollback() {
    let armed = gx_alloc::check::arm();
    let (mut buf, mut reg) = (MarkBuffer::<MARK_BUFFER_BYTES>::ZERO, region_bytes());
    let m0 = buf.open(state(10)).unwrap();
    write(&mut buf, &mut reg, 0, 0, 0, &[1; 8]).unwrap();
    let (root_buf, root_reg) = (buf, reg);
    let caller = buf.open_caller(state(20)).unwrap();
    assert!(buf.has_caller_above(m0) && !buf.has_caller_above(caller));
    buf.close_game(m0).unwrap();
    assert_eq!(buf.close_game(m0), Err(MarkError::NoMark));
    assert_eq!(buf.open_marks(), 2);
    let m2 = buf.open(state(30)).unwrap();
    write(&mut buf, &mut reg, 1, 0, 4, &[2; 8]).unwrap();
    let m3 = buf.open(state(40)).unwrap();
    assert_eq!(buf.close_game(m2), Err(MarkError::NotNewest));
    buf.close_game(m3).unwrap();
    buf.close_game(m2).unwrap();
    assert_eq!(buf.open_marks(), 2);
    let mut target = Flat {
        bytes: &mut reg,
        stride: STRIDE,
    };
    buf.rollback(caller, &mut target, &mut []).unwrap();
    assert_eq!((reg, buf), (root_reg, root_buf));
    assert!(!buf.has_caller_above(m0));
    buf.close_game(m0).unwrap();
    assert_eq!(buf, MarkBuffer::ZERO);
    assert_eq!(armed.disarm(), 0);
}
