//! #391: a hold or a release that changes only `refs` journals that one byte,
//! not the whole 64-byte LKI row (D6, D17; 01 "Bookkeeping worst cases", 03
//! "Undo marks"). A `TriggerPend` that finds an equal image takes one more
//! reference on a live row, and a `TriggerPut` that leaves holders drops one;
//! both journal one `UndoRec` of one stored byte (16 B) against the row's
//! 72 B. Every engine call runs armed: zero allocations.

gx_alloc::install!();

use gx_state::event::emit::{
    LKI_REFS, NO_LKI, TRIG_LKI_WORDS, TRIG_RECORD_WORDS, bytes_to_words, lki_to_bytes, pend,
    pending_to_bytes, trig_put,
};
use gx_state::event::{EmitError, Event, EventKind as K, emit, open_mark, rollback};
use gx_state::journal::{MarkError, NoJournal, Undo, UndoRec, region};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Lki;
use gx_state::store::d08_triggers::Pending;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;

/// The byte of a row that holds `refs` (01's `lki.toml`: `old` 4 B,
/// `new_ref` 4 B, `from`, `to`, `bits_owner`, then `refs`).
const REFS_AT: usize = core::mem::offset_of!(Lki, refs);

/// One `UndoRec` and `k` prior bytes padded to 8: 8 B header, then the bytes.
fn rec(k: usize) -> usize {
    UndoRec::SIZE + k.next_multiple_of(8)
}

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

fn taken(w: &[u32]) -> usize {
    (0..32 * w.len())
        .filter(|&i| w[i / 32] & (1 << (i % 32)) == 0)
        .count()
}

/// A pending record holding one LKI image, filled with `tag`.
fn payload(source: u32, subject: u32, tag: u16, out: &mut [u16]) -> usize {
    let p = Pending {
        source,
        subject,
        ability: 1,
        source_lki: NO_LKI,
        subject_lki: NO_LKI,
        ..Pending::ZERO
    };
    assert!(bytes_to_words(&pending_to_bytes(&p), out));
    let at = TRIG_RECORD_WORDS;
    out[at..at + TRIG_LKI_WORDS].fill(tag);
    TRIG_RECORD_WORDS + TRIG_LKI_WORDS
}

fn pend_ev() -> Event {
    Event::new(K::TriggerPend, 1)
        .with_a(0)
        .with_cause(pend::SUBJECT_LKI)
}

fn put(row: u32) -> Event {
    Event::new(K::TriggerPut, 1)
        .with_c(row)
        .with_cause(trig_put::PUT)
}

/// A store with two pending triggers on one image: the row's `refs` is 2.
fn two_holds() -> (Box<St>, Box<Dv>, usize) {
    let (mut g, mut d) = game();
    let mut w = [0u16; 128];
    let n = payload(5, 6, 9, &mut w);
    em(&mut g, &mut d, pend_ev(), &w[..n]).unwrap();
    em(&mut g, &mut d, pend_ev(), &w[..n]).unwrap();
    let row = g.pending[0].subject_lki as usize;
    assert_eq!(g.pending[1].subject_lki as usize, row);
    assert_eq!(g.lki[row].refs, 2);
    (g, d, row)
}

/// #391 (D17): the second hold of one image takes a reference on a live row,
/// so the fold changes only its `refs` byte and journals only that byte: one
/// `UndoRec` of 1 stored byte (16 B), against the row's whole 72 B.
#[test]
fn a_further_hold_journals_one_byte() {
    let (mut g, mut d) = game();
    let lki0 = taken(&g.lki_free);
    let mut w = [0u16; 128];
    let n = payload(5, 6, 9, &mut w);
    let armed = gx_alloc::check::arm();
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    em(&mut g, &mut d, pend_ev(), &w[..n]).unwrap();
    let row = g.pending[0].subject_lki as usize;
    let before_row = lki_to_bytes(&g.lki[row]);
    let before = g.mark_buffer.head();
    em(&mut g, &mut d, pend_ev(), &w[..n]).unwrap();
    let grow = g.mark_buffer.head() - before;
    // The pending row (8 B header + 24 B), its free word (8 B + the u32
    // padded to 8) and the row's `refs` byte (8 B + 1 B padded to 8).
    let want = rec(Pending::SIZE) + rec(4) + rec(1);
    assert_eq!(grow, want, "a further hold journals the one `refs` byte");
    assert_eq!(rec(1), 16, "one stored byte costs 16 B");
    assert_eq!(g.lki[row].refs, 2, "one more holder");
    assert_eq!(taken(&g.lki_free), lki0 + 1, "the row is shared, not taken");
    // The write itself changed nothing but `refs`.
    let mut after_row = before_row;
    after_row[REFS_AT] = 2;
    assert_eq!(lki_to_bytes(&g.lki[row]), after_row);
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
}

/// #391: the record restores the `refs` byte and nothing else: rolling the
/// further hold back gives the row's 64 bytes, and the whole store, back.
#[test]
fn rollback_restores_the_refs_byte() {
    let (mut g, mut d, row) = two_holds();
    let at_mark = g.clone();
    let row_before = lki_to_bytes(&g.lki[row]);
    let armed = gx_alloc::check::arm();
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let mut w = [0u16; 128];
    let n = payload(5, 6, 9, &mut w);
    em(&mut g, &mut d, pend_ev(), &w[..n]).unwrap();
    assert_eq!(g.lki[row].refs, 3);
    assert_ne!(
        lki_to_bytes(&g.lki[row]),
        row_before,
        "the hold wrote `refs`"
    );
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(lki_to_bytes(&g.lki[row]), row_before, "the row byte-equal");
    assert!(*g == *at_mark, "rollback is byte-equal");
}

/// #391 (D17): a release that leaves holders drops `refs` alone and journals
/// that byte (16 B); the row's other 63 bytes are not in the journal.
#[test]
fn a_release_that_leaves_holders_journals_one_byte() {
    let (mut g, mut d, row) = two_holds();
    let row_before = lki_to_bytes(&g.lki[row]);
    let armed = gx_alloc::check::arm();
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let before = g.mark_buffer.head();
    em(&mut g, &mut d, put(0), &[]).unwrap();
    let grow = g.mark_buffer.head() - before;
    assert_eq!(
        grow,
        rec(Pending::SIZE) + rec(4) + rec(1),
        "a release that leaves a holder journals the one `refs` byte"
    );
    assert_eq!(g.lki[row].refs, 1);
    let mut after_row = row_before;
    after_row[REFS_AT] = 1;
    assert_eq!(lki_to_bytes(&g.lki[row]), after_row);
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(g.lki[row].refs, 2);
    assert_eq!(lki_to_bytes(&g.lki[row]), row_before);
}

/// #391 (D17): the last release frees and zeroes the row, so it journals the
/// whole row (72 B) and the free word, and rollback gives both back.
#[test]
fn a_release_that_frees_journals_the_whole_row() {
    let (mut g, mut d) = game();
    let lki0 = taken(&g.lki_free);
    let mut w = [0u16; 128];
    let n = payload(5, 6, 9, &mut w);
    em(&mut g, &mut d, pend_ev(), &w[..n]).unwrap();
    let row = g.pending[0].subject_lki as usize;
    let row_before = lki_to_bytes(&g.lki[row]);
    let at_mark = g.clone();
    let armed = gx_alloc::check::arm();
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let before = g.mark_buffer.head();
    em(&mut g, &mut d, put(0), &[]).unwrap();
    let grow = g.mark_buffer.head() - before;
    assert_eq!(
        grow,
        rec(Pending::SIZE) + rec(4) + rec(Lki::SIZE) + rec(4),
        "a freeing release journals the whole row and the free word"
    );
    assert_eq!(taken(&g.lki_free), lki0, "the row is free");
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(taken(&g.lki_free), lki0 + 1, "the row is live again");
    assert_eq!(lki_to_bytes(&g.lki[row]), row_before);
    assert!(*g == *at_mark, "rollback is byte-equal");
}

/// #391: a `LKI_REFS` record restores the `refs` byte it names, and any other
/// shape (a length but 1, an offset that is not the `refs` byte or is past
/// the table) is a bad record: rollback reports it and writes nothing.
#[test]
fn a_malformed_refs_record_is_refused() {
    let (mut g, mut d, row) = two_holds();
    let off = Lki::SIZE * row + REFS_AT;
    // The right shape restores, and writes nothing but the byte it names.
    let placed = lki_to_bytes(&g.lki[row]);
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let hd = UndoRec {
        region: region::LKI,
        len: 0,
        target: LKI_REFS,
        offset: off as u16,
        event: 0,
    };
    g.mark_buffer.push(hd, &[0xA5]).unwrap();
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    let mut want = placed;
    want[REFS_AT] = 0xA5;
    assert_eq!(lki_to_bytes(&g.lki[row]), want, "the one byte, and only it");
    let restored = lki_to_bytes(&g.lki[row]);
    let bad = |g: &mut Box<St>, d: &mut Box<Dv>, off: usize, p: &[u8]| {
        let m = open_mark::<Undo, (), St>(g, &()).unwrap();
        let rec_at = g.mark_buffer.head();
        let hd = UndoRec {
            region: region::LKI,
            len: 0,
            target: LKI_REFS,
            offset: off as u16,
            event: 0,
        };
        g.mark_buffer.push(hd, p).unwrap();
        let e = rollback::<Undo, (), St>(g, d, &mut (), m, &mut [], &[]);
        assert_eq!(
            e,
            Err(EmitError::Mark(MarkError::Target(rec_at as u32))),
            "{off}/{p:?}"
        );
        assert_eq!(lki_to_bytes(&g.lki[row]), restored, "nothing was written");
    };
    // Two stored bytes: not the `refs` byte's record.
    bad(&mut g, &mut d, off, &[1, 2]);
    // One byte, but at the row's `attached` field.
    bad(&mut g, &mut d, Lki::SIZE * row + REFS_AT + 1, &[1]);
    // One byte, one row past the table.
    let past = Lki::SIZE * g.lki.len() + REFS_AT;
    bad(&mut g, &mut d, past, &[1]);
}
