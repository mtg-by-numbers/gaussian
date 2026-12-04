//! Savepoints (03 "Savepoints"; D6; handoff gx-f5b1 item 12): an event
//! batch under an open undo mark undoes back to a buffer position without
//! taking a mark level. Checked at every fill of the buffer: rolling back to
//! a savepoint gives the region and the buffer byte-equal to the moment it
//! was opened, the enclosing mark still rolls back to its own start, and the
//! mark stack is never touched.

gx_alloc::install!();

use gx_state::event::{Event, EventKind};
use gx_state::journal::{
    CapacityExceeded, Flat, MAX_MARKS, MarkBuffer, MarkState, UndoRec, region,
};

const STRIDE: usize = 64;
const LEN: usize = 520;

fn region_bytes() -> [u8; 8 * STRIDE] {
    let mut r = [0u8; 8 * STRIDE];
    for (i, b) in r.iter_mut().enumerate() {
        *b = (i * 7 + 3) as u8;
    }
    r
}

fn write(
    buf: &mut MarkBuffer<LEN>,
    reg: &mut [u8],
    target: u16,
    new: &[u8],
) -> Result<bool, CapacityExceeded> {
    let at = target as usize * STRIDE;
    let rec = UndoRec {
        region: region::SLOT,
        len: 0,
        target,
        offset: 0,
        event: 1,
    };
    let kept = buf.push(rec, &reg[at..at + new.len()])?;
    reg[at..at + new.len()].copy_from_slice(new);
    Ok(kept)
}

fn state(top: u16) -> MarkState {
    MarkState {
        top,
        used: top,
        depth: 1,
        cflags: 0,
        decision: [0; 8],
    }
}

fn flat(reg: &mut [u8]) -> Flat<'_> {
    Flat {
        bytes: reg,
        stride: STRIDE,
    }
}

/// With no mark open there is no savepoint: nothing would be recorded.
#[test]
fn no_savepoint_without_a_mark() {
    let mut buf = MarkBuffer::<LEN>::ZERO;
    let armed = gx_alloc::check::arm();
    let sp = buf.savepoint(8);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(sp, None);
    assert_eq!(buf, MarkBuffer::<LEN>::ZERO);
}

/// At every fill of the buffer: open a mark, write `pre` bytes of records,
/// open a savepoint, write until a stall or three records (a keep record
/// among them), roll back to the savepoint. The buffer and region equal
/// the ones at the savepoint, the frame line is back to zero, one mark is
/// still open, and the mark's own rollback restores the original region.
#[test]
fn savepoint_rolls_back_at_every_fill() {
    let keep = Event::new(EventKind::Tap, 4);
    for pre in 0..24usize {
        let mut buf = MarkBuffer::<LEN>::ZERO;
        let mut reg = region_bytes();
        let orig = reg;
        let armed = gx_alloc::check::arm();
        let h = buf.open(state(16)).unwrap();
        let mut filled = true;
        for i in 0..pre {
            if write(&mut buf, &mut reg, (i % 8) as u16, &[i as u8; 9]).is_err() {
                filled = false;
                break;
            }
        }
        let (at_buf, at_reg) = (buf, reg);
        let sp = buf.savepoint(40).unwrap();
        assert_eq!(buf.save_used(), 40);
        let _ = write(&mut buf, &mut reg, 5, &[0xee; 30])
            .and_then(|_| buf.push_keep(4, &[keep]))
            .and_then(|_| write(&mut buf, &mut reg, 6, &[0xdd; 3]));
        buf.rollback_to(sp, &mut flat(&mut reg)).unwrap();
        assert_eq!(armed.disarm(), 0);
        assert_eq!(buf, at_buf, "buffer at pre = {pre}");
        assert_eq!(reg, at_reg, "region at pre = {pre}");
        assert_eq!((buf.save_used(), buf.open_marks()), (0, 1));
        let mut keeps = [Event::ZERO; 4];
        let (_, n) = buf.rollback(h, &mut flat(&mut reg), &mut keeps).unwrap();
        assert_eq!(n, 0);
        assert_eq!(reg, orig, "mark rollback at pre = {pre}");
        assert_eq!(buf, MarkBuffer::<LEN>::ZERO);
        if !filled {
            break;
        }
    }
}

/// A released savepoint keeps its records for the enclosing mark, puts the
/// enclosing savepoint's frame line back, and takes no mark level: four
/// marks can still be open with a savepoint under the newest.
#[test]
fn released_savepoint_records_belong_to_the_mark() {
    let mut buf = MarkBuffer::<LEN>::ZERO;
    let mut reg = region_bytes();
    let orig = reg;
    let armed = gx_alloc::check::arm();
    let mut handles = [None; MAX_MARKS];
    for (i, h) in handles.iter_mut().enumerate() {
        *h = Some(buf.open(state(8 * i as u16)).unwrap());
    }
    let outer = buf.savepoint(24).unwrap();
    let inner = buf.savepoint(32).unwrap();
    assert_eq!(buf.save_used(), 32);
    write(&mut buf, &mut reg, 2, &[0x55; 16]).unwrap();
    buf.release(inner);
    assert_eq!(buf.save_used(), 24);
    buf.release(outer);
    assert_eq!((buf.save_used(), buf.open_marks()), (0, MAX_MARKS));
    let mut keeps = [Event::ZERO; 4];
    buf.rollback(handles[0].unwrap(), &mut flat(&mut reg), &mut keeps)
        .unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(reg, orig);
    assert_eq!(buf, MarkBuffer::<LEN>::ZERO);
}

/// #1626: a mark opened inside a savepoint saves that savepoint's frame line
/// in its reserve; releasing the savepoint puts the line back, so the mark's
/// rollback must not restore the released savepoint's line with none open.
#[test]
fn rollback_after_a_released_savepoint_leaves_no_frame_line() {
    let mut buf = MarkBuffer::<LEN>::ZERO;
    let mut reg = region_bytes();
    let _outer = buf.open(state(8)).unwrap();
    let sp = buf.savepoint(40).unwrap();
    let inner = buf.open(state(16)).unwrap();
    buf.release(sp);
    assert_eq!(buf.save_used(), 0);
    let mut keeps = [Event::ZERO; 4];
    buf.rollback(inner, &mut flat(&mut reg), &mut keeps)
        .unwrap();
    assert_eq!((buf.save_used(), buf.open_marks()), (0, 1));
}
