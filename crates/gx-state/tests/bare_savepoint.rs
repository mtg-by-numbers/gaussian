//! Bare savepoints (03 "Savepoints", D6): with no mark open, a savepoint
//! still keeps records for its own lifetime and takes no mark level.
//! Releasing it drops them with one truncate, and undoing back to it restores
//! them newest first, closing any mark opened since. Each case is checked at
//! every fill of the buffer, armed: zero allocations.

gx_alloc::install!();

use gx_state::journal::{Flat, MarkBuffer, MarkState, UndoRec};

const REGION: usize = 2048;
const LEN: usize = 8192;

/// Writes `n` overlapping records into `region` through `mb`; returns how
/// many fit.
fn write(mb: &mut MarkBuffer<LEN>, region: &mut [u8; REGION], n: usize, salt: usize) -> usize {
    for k in 0..n {
        let len = 1 + (k * 5 + salt) % 20;
        let off = (k * 97 + salt) % (REGION - len);
        let rec = UndoRec {
            region: 0,
            len: 0,
            target: 0,
            offset: off as u16,
            event: k as u16,
        };
        if mb.push(rec, &region[off..off + len]).is_err() {
            return k;
        }
        for b in &mut region[off..off + len] {
            *b = b.wrapping_add(1).wrapping_add(k as u8);
        }
    }
    n
}

fn fresh(n: usize) -> [u8; REGION] {
    core::array::from_fn(|i| (i * 31 + n) as u8)
}

/// At every fill: a bare savepoint journals with no mark open, and undoing
/// back to it gives the region and the buffer back byte-equal. Releasing
/// one keeps the writes and leaves the buffer empty (all zero), so nothing
/// carries into the next decision.
#[test]
fn a_bare_savepoint_undoes_and_releases_at_every_fill() {
    let mut mb = Box::new(MarkBuffer::<LEN>::ZERO);
    let mut fills = 0;
    for n in 1.. {
        let mut region = Box::new(fresh(n));
        let before = *region;
        let armed = gx_alloc::check::arm();
        assert!(!mb.is_open());
        let sp = mb.bare(40);
        assert!(mb.is_open() && mb.open_marks() == 0 && mb.save_used() == 40);
        let got = write(&mut mb, &mut region, n, n);
        let mut t = Flat {
            bytes: &mut region[..],
            stride: 0,
        };
        mb.rollback_to(sp, &mut t).unwrap();
        assert!(*region == before, "undone after {got} records");
        assert!(*mb == MarkBuffer::ZERO, "buffer empty after undo");
        let sp = mb.bare(40);
        write(&mut mb, &mut region, n, n);
        let written = *region;
        mb.release(sp);
        assert_eq!(armed.disarm(), 0);
        assert!(*region == written);
        assert!(*mb == MarkBuffer::ZERO, "release drops the records");
        fills += 1;
        if got < n {
            break;
        }
    }
    assert!(fills > 200, "filled after {fills} rounds");
}

/// A mark opened inside a bare savepoint (a cast begun by the answer, CR
/// 601.2a): undoing back to the savepoint restores the mark's records too
/// and closes the mark, at every fill. Under an open mark `bare` is an
/// ordinary savepoint and leaves the marks alone.
#[test]
fn undoing_a_bare_savepoint_closes_a_mark_opened_inside() {
    let mut mb = Box::new(MarkBuffer::<LEN>::ZERO);
    for n in 1..200 {
        let mut region = Box::new(fresh(n));
        let before = *region;
        let armed = gx_alloc::check::arm();
        let sp = mb.bare(8);
        let a = write(&mut mb, &mut region, n, 3);
        let h = mb.open(MarkState::default()).unwrap();
        let b = write(&mut mb, &mut region, n, 7);
        assert_eq!(sp.marks, 0);
        assert_eq!(mb.open_marks(), 1);
        let mut t = Flat {
            bytes: &mut region[..],
            stride: 0,
        };
        mb.rollback_to(sp, &mut t).unwrap();
        assert_eq!(armed.disarm(), 0);
        assert!(*region == before, "undone after {a} + {b} records");
        assert!(*mb == MarkBuffer::ZERO);
        assert!(mb.close(h).is_err(), "the inner mark is closed");
    }
    let h = mb.open(MarkState::default()).unwrap();
    let sp = mb.bare(16);
    assert!(!sp.bare && sp.marks == 1);
    mb.release(sp);
    assert_eq!(mb.open_marks(), 1);
    mb.close(h).unwrap();
    assert!(*mb == MarkBuffer::ZERO);
}

/// #1627: a bare savepoint released after a mark opened leaves its records
/// below that mark, owned by none; rolling back the last mark must empty the
/// buffer, as closing it does.
#[test]
fn rolling_back_the_last_mark_empties_what_a_released_bare_savepoint_left() {
    let mut mb = Box::new(MarkBuffer::<LEN>::ZERO);
    let mut region = Box::new(fresh(1));
    let sp = mb.bare(8);
    write(&mut mb, &mut region, 3, 1);
    let h = mb.open(MarkState::default()).unwrap();
    mb.release(sp);
    assert!(mb.head() > 0);
    let mut t = Flat {
        bytes: &mut region[..],
        stride: 0,
    };
    mb.rollback(h, &mut t, &mut []).unwrap();
    assert_eq!(mb.head(), 0);
    assert!(*mb == MarkBuffer::ZERO);
}
