//! The undo record and its rollback (03 "Undo marks", D6; P10, REVIEW-main
//! F32 and F38): rollback restores the records newest first in one linear
//! pass at every fill of the buffer, byte-equal, and sets dirty exactly the
//! facets of the bits it restored. Every engine call runs armed: zero
//! allocations.

gx_alloc::install!();

use gx_state::event::{EmitDerived, Event, emit, facet, open_mark, rollback};
use gx_state::journal::{Flat, MarkBuffer, MarkState, NoJournal, UndoRec};
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;

fn creature_on_battlefield() -> (Box<St>, ObjRef) {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let ev = Event::zone_move(
        0,
        0,
        pack_dest(zone::battlefield(4), Pos::Bottom),
        Cause::Create,
    )
    .with_b(500);
    let o = emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
    (g, o)
}

/// F32 (D6, D11): a rolled-back tap sets dirty `TAPPED` on the land and
/// bumps its generation, and sets dirty none of the other facets that share
/// the status word (`CHARS_BASE` among them), so `ce` and `chars` stay
/// fresh. The old rollback set every status facet dirty on any status byte.
#[test]
fn a_rolled_back_tap_sets_dirty_only_tapped() {
    let (mut g, land) = creature_on_battlefield();
    let mut d = Box::new(Dv::ZERO);
    let snap = *g;
    let armed = gx_alloc::check::arm();
    let m = open_mark::<NoJournal, (), St>(&mut g, &()).unwrap();
    emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &Event::tap(1, land.to_u32()), &[]).unwrap();
    // Every view refreshed after the tap: nothing dirty.
    *d = Dv::ZERO;
    rollback::<NoJournal, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert_eq!(armed.disarm(), 0, "rollback allocated");
    assert!(*g == snap, "rollback is byte-equal");
    let r = d.regions();
    let dirty = r.dirty_slot(land.slot as usize);
    assert_eq!(dirty, facet::TAPPED, "only the restored bit's facet");
    assert_eq!(r.generation(facet::bit::CHARS_BASE as usize), 0);
    assert_ne!(r.generation(facet::bit::TAPPED as usize), 0);
}

/// Bytes of the region the buffer tests write.
const REGION: usize = 4096;
/// A small buffer, so the test fills it whole.
const LEN: usize = 16_384;

/// The `k`-th write: a record offset and a prior-byte length (1 to 24, so
/// records of 16, 24 and 32 bytes mix and overlap one another).
fn write_of(k: usize) -> (usize, usize) {
    let len = 1 + (k * 7) % 24;
    ((k * 131) % (REGION - len), len)
}

/// F38 (D6): at every fill of the buffer, from one record to full, rolling
/// back to the mark restores the region byte-equal and leaves the buffer
/// byte-equal to the one at the mark. The writes overlap, so only a
/// newest-first restore gives the region back; past 64 and past 128
/// records the old chunked walk and the new segmented one both cover it.
#[test]
fn rollback_is_byte_equal_at_every_fill() {
    let mut mb = Box::new(MarkBuffer::<LEN>::ZERO);
    let mut region = Box::new([0u8; REGION]);
    let mut fills = 0usize;
    for n in 1.. {
        for (i, b) in region.iter_mut().enumerate() {
            *b = (i * 13 + n) as u8;
        }
        let before = *region;
        let at_mark = *mb;
        let armed = gx_alloc::check::arm();
        let h = mb.open(MarkState::default()).unwrap();
        let mut pushed = 0;
        for k in 0..n {
            let (off, len) = write_of(k);
            let rec = UndoRec {
                region: 0,
                len: 0,
                target: 0,
                offset: off as u16,
                event: k as u16,
            };
            if mb.push(rec, &region[off..off + len]).is_err() {
                break;
            }
            pushed += 1;
            for b in &mut region[off..off + len] {
                *b = b.wrapping_add(1u8.wrapping_add(k as u8));
            }
        }
        let mut t = Flat {
            bytes: &mut region[..],
            stride: 0,
        };
        mb.rollback(h, &mut t, &mut []).unwrap();
        assert_eq!(armed.disarm(), 0, "rollback allocated");
        assert!(
            *region == before,
            "region byte-equal after {pushed} records"
        );
        assert!(*mb == at_mark, "buffer byte-equal after {pushed} records");
        fills += 1;
        if pushed < n {
            break;
        }
    }
    assert!(fills > 500, "the buffer filled after {fills} rounds");
}
