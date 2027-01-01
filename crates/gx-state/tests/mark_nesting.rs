//! Nested undo marks and keep records (D6; CR 734.1; 03 "Undo marks", "Keep
//! records"): a keep record belongs to the mark that was
//! newest when it was pushed. Closing that mark commits it, so an enclosing
//! mark rolls back to exactly its own start and re-emits none of it; rolling
//! back the owning mark (or an older one while it is still open) re-emits
//! it. Checked at every fill of the buffer.

gx_alloc::install!();

use gx_state::event::{Event, EventKind};
use gx_state::journal::{CapacityExceeded, Flat, MarkBuffer, MarkState, UndoRec, region};

const STRIDE: usize = 64;
const LEN: usize = 520;

fn region_bytes() -> [u8; 8 * STRIDE] {
    let mut r = [0u8; 8 * STRIDE];
    for (i, b) in r.iter_mut().enumerate() {
        *b = (i * 5 + 1) as u8;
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

/// One nested attempt at a fill: the outer mark writes, the inner mark
/// writes, keeps a shuffle with its order and closes. Returns false when a
/// push stalled (the attempt stops there).
fn attempt(buf: &mut MarkBuffer<LEN>, reg: &mut [u8]) -> bool {
    let shuffle = Event::new(EventKind::Shuffle, 2).with_seat(1);
    let Ok(_) = write(buf, reg, 1, &[0xa1; 12]) else {
        return false;
    };
    let Ok(inner) = buf.open(state(20)) else {
        return false;
    };
    let ok = write(buf, reg, 2, &[0xb2; 20]).is_ok()
        && buf.push_keep(2, &[shuffle]).is_ok()
        && buf.push_keep_data(0, 0, &[3, 1, 2]).is_ok()
        && write(buf, reg, 3, &[0xc3; 4]).is_ok();
    buf.close(inner).unwrap();
    ok
}

/// At every fill of the buffer, a closed inner mark's keep records do
/// not come back when the outer mark rolls back; the region and the buffer
/// are byte-equal to their state at the outer mark.
#[test]
fn an_outer_rollback_reemits_no_closed_inner_keeps_at_every_fill() {
    let armed = gx_alloc::check::arm();
    let mut fills = 0;
    let mut base = MarkBuffer::<LEN>::ZERO;
    let mut base_reg = region_bytes();
    let _root = base.open(state(1)).unwrap();
    loop {
        let (mut buf, mut reg) = (base, base_reg);
        let outer = buf.open(state(10)).unwrap();
        attempt(&mut buf, &mut reg);
        let mut keeps = [Event::ZERO; 4];
        let mut words = [0u16; 8];
        let (st, n) = buf
            .rollback_kept(outer, &mut flat(&mut reg), &mut keeps, &mut words)
            .unwrap();
        assert_eq!((st.top, n), (10, 0), "at {} B free", base.free());
        assert_eq!(reg, base_reg, "at {} B free", base.free());
        assert_eq!(buf, base, "at {} B free", base.free());
        fills += 1;
        // Fill the base by one 16-byte record, under the root mark.
        if write(&mut base, &mut base_reg, 7, &[fills as u8; 8]).is_err() {
            break;
        }
    }
    assert!(fills > 20);
    assert_eq!(armed.disarm(), 0);
}

/// The owning mark still gets its keeps back, with the shuffle's order; a
/// keep pushed while the outer mark is newest comes back from the outer
/// rollback, and the closed inner mark's does not.
#[test]
fn keeps_come_back_only_for_their_own_open_mark() {
    let armed = gx_alloc::check::arm();
    let shuffle = Event::new(EventKind::Shuffle, 2).with_seat(1);
    let reveal = Event::new(EventKind::Reveal, 3);
    let mut buf = MarkBuffer::<LEN>::ZERO;
    let mut reg = region_bytes();
    let before = reg;

    let inner_only = {
        let outer = buf.open(state(10)).unwrap();
        let inner = buf.open(state(20)).unwrap();
        write(&mut buf, &mut reg, 2, &[9; 8]).unwrap();
        buf.push_keep(2, &[shuffle]).unwrap();
        buf.push_keep_data(0, 0, &[3, 1, 2]).unwrap();
        let mut keeps = [Event::ZERO; 2];
        let mut words = [0u16; 4];
        let (_, n) = buf
            .rollback_kept(inner, &mut flat(&mut reg), &mut keeps, &mut words)
            .unwrap();
        buf.rollback(outer, &mut flat(&mut reg), &mut []).unwrap();
        (n, keeps[0].c(), words)
    };
    assert_eq!(inner_only, (1, 0, [3, 1, 2, 0]));
    assert_eq!(reg, before);

    let outer = buf.open(state(10)).unwrap();
    buf.push_keep(3, &[reveal]).unwrap();
    let inner = buf.open(state(20)).unwrap();
    buf.push_keep(2, &[shuffle]).unwrap();
    buf.push_keep_data(0, 0, &[3, 1, 2]).unwrap();
    buf.close(inner).unwrap();
    let mut keeps = [Event::ZERO; 2];
    let mut words = [0u16; 4];
    let (_, n) = buf
        .rollback_kept(outer, &mut flat(&mut reg), &mut keeps, &mut words)
        .unwrap();
    assert_eq!((n, keeps[0]), (1, reveal));
    assert_eq!(words, [0; 4]);
    assert_eq!(buf, MarkBuffer::ZERO);
    assert_eq!(armed.disarm(), 0);
}

/// Rolling back an outer mark while the inner mark is still open re-emits
/// the inner mark's keeps: both marks are rolled back past.
#[test]
fn an_open_inner_marks_keeps_come_back_from_the_outer_rollback() {
    let armed = gx_alloc::check::arm();
    let reveal = Event::new(EventKind::Reveal, 3);
    let mut buf = MarkBuffer::<LEN>::ZERO;
    let mut reg = region_bytes();
    let outer = buf.open(state(10)).unwrap();
    let _inner = buf.open(state(20)).unwrap();
    buf.push_keep(3, &[reveal]).unwrap();
    let mut keeps = [Event::ZERO; 1];
    let (_, n) = buf
        .rollback(outer, &mut flat(&mut reg), &mut keeps)
        .unwrap();
    assert_eq!((n, keeps[0]), (1, reveal));
    assert_eq!(armed.disarm(), 0);
}

/// A keep of an older mark comes back from that mark's rollback, never from one of a mark above it.
#[test]
fn a_keep_of_an_older_mark_stays_out_of_the_newer_marks_rollback() {
    let armed = gx_alloc::check::arm();
    let leave = Event::new(EventKind::SeatLeaves, 0).with_b(2);
    let mut buf = MarkBuffer::<LEN>::ZERO;
    let mut reg = region_bytes();
    let cast = buf.open(state(10)).unwrap();
    let above = buf.open(state(20)).unwrap();
    assert!(buf.push_keep_of(cast, 0, &[leave]).unwrap());
    let (_, n) = buf.rollback(above, &mut flat(&mut reg), &mut []).unwrap();
    assert_eq!(n, 0);
    assert!(!buf.push_keep_of(above, 0, &[leave]).unwrap(), "a closed mark");
    let above = buf.open(state(20)).unwrap();
    buf.push_keep_of(cast, 0, &[leave]).unwrap();
    buf.close(above).unwrap();
    let mut keeps = [Event::ZERO; 1];
    let (_, n) = buf.rollback(cast, &mut flat(&mut reg), &mut keeps).unwrap();
    assert_eq!((n, keeps[0]), (1, leave));
    assert_eq!(armed.disarm(), 0);
}
