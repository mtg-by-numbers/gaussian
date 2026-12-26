//! Sparse pending trigger table in the state blob (#7557 part 1):
//! free-mask words (padding bits zero) followed by only the live `Pending`
//! rows in ascending row order. Tests empty, holes, completely full at 2/4/8
//! seats, open-mark rollback with holes, canonical equality across holes and
//! row order, malformed pending sections refused without panic, bounds at or
//! under main, and refusal of the previous schema version.

gx_alloc::install!();

use gx_blob::codec::blob_hash;
use gx_blob::schema::d12_state_blob::BlobHeader;
use gx_blob::schema::{self, Section, frame};
use gx_blob::{CodecError, Invalid, StoreCodec};
use gx_state::event::emit::{
    NO_LKI, TRIG_RECORD_WORDS, bytes_to_words, pending_to_bytes, trig_put,
};
use gx_state::event::{Event, EventKind as K, emit, open_mark, rollback};
use gx_state::journal::{NoJournal, Undo};
use gx_state::store::d08_triggers::Pending;
use gx_state::zone::{self, Cause, Pos, pack_dest};

const HEAD: usize = BlobHeader::SIZE;
const HASH_AT: usize = core::mem::offset_of!(BlobHeader, hash);
const SCHEMA_AT: usize = core::mem::offset_of!(BlobHeader, schema);

/// Re-seals a hand-edited blob so only the edited fact is wrong.
fn reseal(b: &mut [u8]) {
    let (head, body) = b.split_at(HEAD);
    let h = blob_hash(head, body).to_le_bytes();
    b[HASH_AT..HASH_AT + 16].copy_from_slice(&h);
}

/// Walks actual section frame lengths in `blob` to find section `name`:
/// returns `(frame_offset, payload_offset, payload_len)`.
fn find_section(blob: &[u8], sections: &[Section], name: &str) -> (usize, usize, usize) {
    let mut at = HEAD;
    for s in sections {
        let len = u32::from_le_bytes(blob[at + frame::LEN..at + frame::SIZE].try_into().unwrap())
            as usize;
        if s.name == name {
            return (at, at + frame::SIZE, len);
        }
        at += frame::SIZE + len;
    }
    panic!("section `{name}` not found");
}

fn make_pending(src: u32, sub: u32, ability: u16, amount: u16, ctl: u8) -> Pending {
    Pending {
        source: src,
        subject: sub,
        ability,
        amount,
        batch: 1,
        source_lki: NO_LKI,
        subject_lki: NO_LKI,
        controller: ctl,
        ..Pending::ZERO
    }
}

fn put_pending_row(pending: &mut [Pending], free: &mut [u32], row: usize, p: Pending) {
    pending[row] = p;
    zone::set_bit(free, row, false);
}

macro_rules! suite {
    ($m:ident, $n:literal) => {
        mod $m {
            use super::*;
            use gx_blob::canon::$m::{Work as CanonWork, canon};
            use gx_state::store::$m;

            type St = $m::Store;
            type Dv = $m::Derived;
            const N: usize = $n;
            const ROWS: usize = $m::PENDING_ROWS;
            const MASK_WORDS: usize = gx_state::store::mask_words(ROWS);
            const MASK_BYTES: usize = MASK_WORDS * 4;

            fn base_game() -> (Box<St>, Box<Dv>, [u32; 3]) {
                let mut g = Box::new(St::EMPTY);
                let mut d = Box::new(Dv::ZERO);
                let bf = pack_dest(zone::battlefield(N), Pos::Bottom);
                for slot in 0..3u32 {
                    let ev = Event::zone_move(0, slot, bf, Cause::Create).with_b(100 + slot);
                    emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
                }
                let refs = [
                    g.obj(0).unwrap().to_u32(),
                    g.obj(1).unwrap().to_u32(),
                    g.obj(2).unwrap().to_u32(),
                ];
                (g, d, refs)
            }

            fn dirty_store(src: u32) -> Box<St> {
                let mut g = Box::new(St::EMPTY);
                for i in 0..ROWS {
                    let p = make_pending(src, src, 50 + i as u16, 999, (i % N) as u8);
                    put_pending_row(&mut g.pending, &mut g.pending_free, i, p);
                }
                g
            }

            fn canon_bytes(g: &St) -> Vec<u8> {
                let mut w = Box::new(CanonWork::ZERO);
                let mut out = Box::new(St::EMPTY);
                let mut buf = vec![0u8; St::BYTES];
                let n = canon(g, &mut w, &mut out).unwrap().encode(&mut buf).unwrap();
                buf.truncate(n);
                buf
            }

            /// Empty pending table writes only the free mask and loads every row empty and free.
            #[test]
            fn empty_pending_table_writes_mask_only() {
                let (g, _, refs) = base_game();
                let mut buf = vec![0u8; St::BYTES];
                let mut into = dirty_store(refs[0]);
                let armed = gx_alloc::check::arm();
                let n = g.encode(&mut buf).unwrap();
                into.decode(&buf[..n]).unwrap();
                assert_eq!(armed.disarm(), 0);
                assert_eq!(n, St::BYTES - ROWS * Pending::SIZE);
                let (_, _, p_len) = find_section(&buf[..n], &schema::$m::SECTIONS, "pending");
                assert_eq!(p_len, MASK_BYTES, "empty pending section is the mask alone");
                assert!(*into == *g);
                assert!(into.pending.iter().all(|p| *p == Pending::ZERO));
                assert!(into.pending_free == gx_state::store::free_mask(ROWS));
            }

            /// A table with holes writes only the mask and live rows; dirty free rows are ignored.
            #[test]
            fn table_with_holes_round_trips_and_ignores_free_rows() {
                let (mut g, _, refs) = base_game();
                let used_rows = [1usize, 17, ROWS / 2, ROWS - 1];
                for (k, &row) in used_rows.iter().enumerate() {
                    let p = make_pending(
                        refs[k % 3],
                        refs[(k + 1) % 3],
                        10 + k as u16,
                        k as u16,
                        (k % N) as u8,
                    );
                    put_pending_row(&mut g.pending, &mut g.pending_free, row, p);
                }
                let mut buf = vec![0u8; St::BYTES];
                let n = g.encode(&mut buf).unwrap();
                let (_, _, p_len) = find_section(&buf[..n], &schema::$m::SECTIONS, "pending");
                assert_eq!(p_len, MASK_BYTES + used_rows.len() * Pending::SIZE);
                // Dirty free row does not change encoded bytes or hash.
                let mut dirty_free = g.clone();
                dirty_free.pending[0] = make_pending(refs[0], refs[1], 77, 88, 0);
                let mut buf2 = vec![0u8; St::BYTES];
                let n2 = dirty_free.encode(&mut buf2).unwrap();
                assert_eq!(&buf[..n], &buf2[..n2], "free rows do not affect bytes or hash");
                // Decodes cleanly over a completely full store, byte-equal to `g`.
                let mut into = dirty_store(refs[0]);
                into.decode(&buf[..n]).unwrap();
                assert!(*into == *g);
                for row in 0..ROWS {
                    let expect_used = used_rows.contains(&row);
                    assert_eq!(!zone::bit(&into.pending_free, row), expect_used, "row {row}");
                    if !expect_used {
                        assert_eq!(into.pending[row], Pending::ZERO);
                    }
                }
            }

            /// A completely full table fits in `BYTES`, and with an open mark fits in `MAX_BYTES`.
            #[test]
            fn completely_full_table_fits_and_round_trips() {
                let (mut g, _, refs) = base_game();
                for i in 0..ROWS {
                    let p = make_pending(
                        refs[i % 3],
                        refs[(i + 1) % 3],
                        1 + i as u16,
                        i as u16,
                        (i % N) as u8,
                    );
                    put_pending_row(&mut g.pending, &mut g.pending_free, i, p);
                }
                let mut buf = vec![0u8; St::BYTES];
                let mut into = Box::new(St::EMPTY);
                let armed = gx_alloc::check::arm();
                let n = g.encode(&mut buf).unwrap();
                into.decode(&buf[..n]).unwrap();
                assert_eq!(armed.disarm(), 0);
                assert_eq!(n, St::BYTES, "full table reaches BYTES bound");
                assert!(*into == *g);
                // L1 with an open mark and a full table fits in MAX_BYTES.
                let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
                let mut l1 = vec![0u8; St::MAX_BYTES];
                let k = g.encode(&mut l1).unwrap();
                assert!(k <= St::MAX_BYTES);
                let mut into_l1 = Box::new(St::EMPTY);
                into_l1.decode(&l1[..k]).unwrap();
                assert!(*into_l1 == *g);
                let mut d = Box::new(Dv::ZERO);
                rollback::<Undo, (), St>(&mut into_l1, &mut d, &mut (), m, &mut [], &[]).unwrap();
            }

            /// An open undo mark that drops a trigger with holes in `pending` rolls back cleanly.
            #[test]
            fn open_mark_with_holes_rolls_back_after_load() {
                let (mut g, mut d, refs) = base_game();
                let p1 = make_pending(refs[0], refs[1], 3, 10, 0);
                let p5 = make_pending(refs[1], refs[2], 4, 20, (1 % N) as u8);
                put_pending_row(&mut g.pending, &mut g.pending_free, 1, p1);
                put_pending_row(&mut g.pending, &mut g.pending_free, 5, p5);
                let before = g.clone();
                let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
                let drop_ev = Event::new(K::TriggerPut, 2)
                    .with_c(5)
                    .with_cause(trig_put::DROP);
                emit::<Undo, (), St>(&mut g, &mut d, &mut (), &drop_ev, &[]).unwrap();
                let mut buf = vec![0u8; St::MAX_BYTES];
                let n = g.encode(&mut buf).unwrap();
                let mut into = dirty_store(refs[0]);
                into.decode(&buf[..n]).unwrap();
                assert!(*into == *g);
                rollback::<Undo, (), St>(&mut into, &mut d, &mut (), m, &mut [], &[]).unwrap();
                assert!(into.pending == before.pending);
                assert!(into.pending_free == before.pending_free);
            }

            /// Two paths that left different holes (and swapped row positions) give
            /// equal canonical bytes and equal hash.
            #[test]
            fn same_game_with_different_holes_gives_equal_canonical_bytes() {
                let (mut g1, mut d1, refs) = base_game();
                let (mut g2, mut d2, _) = base_game();
                let pend_ev = |g: &mut St, d: &mut Dv, p: Pending| {
                    let mut w = [0u16; TRIG_RECORD_WORDS];
                    assert!(bytes_to_words(&pending_to_bytes(&p), &mut w));
                    emit::<NoJournal, (), St>(g, d, &mut (), &Event::new(K::TriggerPend, 1), &w)
                        .unwrap();
                };
                let drop_ev = |g: &mut St, d: &mut Dv, row: u32| {
                    let ev = Event::new(K::TriggerPut, 2)
                        .with_c(row)
                        .with_cause(trig_put::DROP);
                    emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]).unwrap();
                };
                let dummy = make_pending(refs[2], refs[2], 99, 0, 0);
                let t1 = make_pending(refs[0], refs[1], 11, 5, 0);
                let t2 = make_pending(refs[1], refs[2], 12, 6, (1 % N) as u8);
                pend_ev(&mut g1, &mut d1, dummy);
                pend_ev(&mut g1, &mut d1, t1);
                pend_ev(&mut g1, &mut d1, dummy);
                pend_ev(&mut g1, &mut d1, t2);
                drop_ev(&mut g1, &mut d1, 0);
                drop_ev(&mut g1, &mut d1, 2);
                pend_ev(&mut g2, &mut d2, t2);
                pend_ev(&mut g2, &mut d2, t1);
                assert!(g1.pending != g2.pending);
                let (b1, b2) = (canon_bytes(&g1), canon_bytes(&g2));
                assert_eq!(b1, b2, "holes and row order are invisible in canonical bytes");
                assert_eq!(
                    gx_blob::codec::hash(&b1),
                    gx_blob::codec::hash(&b2),
                    "equal hash"
                );
            }

            /// Truncation inside mask or rows, short payload, row-count/length mismatch,
            /// trailing bytes in section, and non-zero padding bits are refused cleanly.
            #[test]
            fn malformed_pending_sections_are_refused_without_panic() {
                let (mut g, _, refs) = base_game();
                put_pending_row(
                    &mut g.pending,
                    &mut g.pending_free,
                    2,
                    make_pending(refs[0], refs[1], 7, 1, 0),
                );
                put_pending_row(
                    &mut g.pending,
                    &mut g.pending_free,
                    9,
                    make_pending(refs[1], refs[2], 8, 2, 0),
                );
                let mut buf = vec![0u8; St::BYTES];
                let n = g.encode(&mut buf).unwrap();
                let blob = &buf[..n];
                let (f_at, p_at, p_len) = find_section(blob, &schema::$m::SECTIONS, "pending");
                let keep = dirty_store(refs[0]);
                let mut into = keep.clone();

                // 1. Cut off at every byte inside the pending section (mask and rows).
                for k in p_at..p_at + p_len {
                    assert!(
                        matches!(into.decode(&blob[..k]), Err(CodecError::Truncated { .. })),
                        "cut at {k}"
                    );
                }

                // 2. Payload shorter than the free mask.
                let mut short_mask = blob[..f_at + frame::LEN].to_vec();
                short_mask.extend_from_slice(&((MASK_BYTES - 1) as u32).to_le_bytes());
                short_mask.extend_from_slice(&blob[p_at..p_at + MASK_BYTES - 1]);
                short_mask.extend_from_slice(&blob[p_at + p_len..]);
                reseal(&mut short_mask);
                assert!(matches!(
                    into.decode(&short_mask),
                    Err(CodecError::Length { found, want, .. })
                        if found as usize == MASK_BYTES - 1 && want as usize == MASK_BYTES
                ));

                // 3. Mask claims 3 live rows while section carries only 2 (length mismatch).
                let mut fewer_rows = blob.to_vec();
                fewer_rows[p_at] &= !1; // mark row 0 live too -> 3 live rows
                reseal(&mut fewer_rows);
                assert!(matches!(
                    into.decode(&fewer_rows),
                    Err(CodecError::Length { found, want, .. })
                        if found as usize == p_len
                            && want as usize == MASK_BYTES + 3 * Pending::SIZE
                ));

                // 4. Extra bytes inside the pending section past the mask's live rows.
                let mut extra_bytes = blob[..f_at + frame::LEN].to_vec();
                extra_bytes.extend_from_slice(&((p_len + Pending::SIZE) as u32).to_le_bytes());
                extra_bytes.extend_from_slice(&blob[p_at..p_at + p_len]);
                extra_bytes.extend_from_slice(&[0u8; Pending::SIZE]);
                extra_bytes.extend_from_slice(&blob[p_at + p_len..]);
                reseal(&mut extra_bytes);
                assert!(matches!(
                    into.decode(&extra_bytes),
                    Err(CodecError::Length { found, want, .. })
                        if found as usize == p_len + Pending::SIZE && want as usize == p_len
                ));

                // 5. Non-zero padding bit past the last row (where the mask has padding bits).
                if ROWS < 32 * MASK_WORDS {
                    for pad_bit in [ROWS, 32 * MASK_WORDS - 1] {
                        let word = pad_bit / 32;
                        let bit = pad_bit % 32;
                        let mut bad_pad = blob.to_vec();
                        let at = p_at + 4 * word;
                        let mut w = u32::from_le_bytes(bad_pad[at..at + 4].try_into().unwrap());
                        w |= 1u32 << bit;
                        bad_pad[at..at + 4].copy_from_slice(&w.to_le_bytes());
                        reseal(&mut bad_pad);
                        assert_eq!(
                            into.decode(&bad_pad),
                            Err(CodecError::Invalid(Invalid::PendingPad { word: word as u8 })),
                            "pad bit {pad_bit}"
                        );
                    }
                } else {
                    assert_eq!(ROWS, 32 * MASK_WORDS);
                }

                assert!(*into == *keep, "no refused decode wrote the store");
            }
        }
    };
}

suite!(n2, 2);
suite!(n4, 4);
suite!(n8, 8);

/// `BYTES` and `MAX_BYTES` stay at or under main's four bounds, and a save of the
/// schema version before #7557 (`0x5350`) is refused with `CodecError::Schema`.
#[test]
fn bounds_do_not_exceed_main_and_previous_version_is_refused() {
    use gx_state::store::{n4, n8};
    // Main's four bounds before #7557 (12-state-blob.md):
    const MAIN_N4_BYTES: usize = 85_692;
    const MAIN_N4_MAX_BYTES: usize = 131_300;
    const MAIN_N8_BYTES: usize = 168_132;
    const MAIN_N8_MAX_BYTES: usize = 258_860;
    const {
        assert!(n4::Store::BYTES <= MAIN_N4_BYTES);
        assert!(n4::Store::MAX_BYTES <= MAIN_N4_MAX_BYTES);
        assert!(n8::Store::BYTES <= MAIN_N8_BYTES);
        assert!(n8::Store::MAX_BYTES <= MAIN_N8_MAX_BYTES);
    }
    assert_eq!(n4::Store::BYTES, 85_684);
    assert_eq!(n4::Store::MAX_BYTES, 131_292);
    assert_eq!(n8::Store::BYTES, 168_124);
    assert_eq!(n8::Store::MAX_BYTES, 258_852);

    const PREV_SCHEMA: u16 = 0x5350;
    assert_ne!(n4::Store::SCHEMA, PREV_SCHEMA);
    let g = Box::new(n4::Store::EMPTY);
    let mut buf = vec![0u8; n4::Store::BYTES];
    let n = g.encode(&mut buf).unwrap();
    let mut old = buf[..n].to_vec();
    old[SCHEMA_AT..SCHEMA_AT + 2].copy_from_slice(&PREV_SCHEMA.to_le_bytes());
    reseal(&mut old);
    let mut into = Box::new(n4::Store::EMPTY);
    assert_eq!(
        into.decode(&old),
        Err(CodecError::Schema {
            found: PREV_SCHEMA,
            want: n4::Store::SCHEMA,
        })
    );
}
