//! Games saved before the pending area grew from 160 rows to 215 at four seats (#6576): the
//! blob they are in has shorter `pending` and `pending_free` sections, and loads as the game
//! it was, with the new rows free.

gx_alloc::install!();

use gx_blob::schema::{self, Section, frame, n4};
use gx_blob::{CodecError, StoreCodec, codec};
use gx_state::event::{Event, EventKind, emit, open_mark, rollback};
use gx_state::journal::Undo;
use gx_state::store::d08_triggers::Pending;
use gx_state::store::n4 as store4;
use gx_state::zone;

type St = store4::Store;

const HEAD: usize = schema::d12_state_blob::BlobHeader::SIZE;
const HASH: usize = core::mem::offset_of!(schema::d12_state_blob::BlobHeader, hash);
/// The rows of the pending area before #6576.
const ROWS: usize = 160;
/// The words of its free mask: whole 8-byte words, so the sixth says "in use" of no row.
const WORDS: usize = 6;

/// A game whose first `n` pending rows are in use.
fn waiting(n: usize) -> Box<St> {
    let mut g = Box::new(St::EMPTY);
    for i in 0..n {
        g.pending[i] = Pending {
            source: (i as u32) | 1 << 16,
            ability: 7 + i as u16,
            amount: i as u16,
            controller: (i % 4) as u8,
            ..Pending::ZERO
        };
        zone::set_bit(&mut g.pending_free, i, false);
    }
    g
}

/// The offset of section `name`'s frame in `table`.
fn at(table: &[Section], name: &str) -> usize {
    let before = table.iter().take_while(|s| s.name != name);
    HEAD + before.map(|s| frame::SIZE + s.bytes).sum::<usize>()
}

/// `blob` as the program before #6576 wrote it: the two sections cut to 160 rows and six
/// words, the bits of the sixth word clear, the hash of what is left.
fn older(blob: &[u8]) -> Vec<u8> {
    let (rows, mask) = (at(&n4::SECTIONS, "pending"), at(&n4::SECTIONS, "pending_free"));
    let after = at(&n4::SECTIONS, "delayed");
    let mut out = blob[..rows + frame::LEN].to_vec();
    out.extend(((ROWS * Pending::SIZE) as u32).to_le_bytes());
    out.extend(&blob[rows + frame::SIZE..][..ROWS * Pending::SIZE]);
    out.extend(&blob[mask..mask + frame::LEN]);
    out.extend(((WORDS * 4) as u32).to_le_bytes());
    out.extend(&blob[mask + frame::SIZE..][..ROWS / 8]);
    out.extend([0u8; 4 * (WORDS - ROWS / 32)]);
    out.extend(&blob[after..]);
    let hash = codec::blob_hash(&out[..HEAD], &out[HEAD..]).to_le_bytes();
    out[HASH..HASH + 16].copy_from_slice(&hash);
    out
}

/// A store with no free pending row and other rows past the 160th, to load over.
fn dirty() -> Box<St> {
    waiting(store4::PENDING_ROWS)
}

#[test]
fn the_older_table_is_the_one_of_160_rows() {
    let bytes = |name: &str| n4::OLDER.iter().find(|s| s.name == name).unwrap().bytes;
    assert_eq!(bytes("pending"), ROWS * Pending::SIZE);
    assert_eq!(bytes("pending_free"), 4 * WORDS);
    let differ = n4::OLDER.iter().zip(&n4::SECTIONS).filter(|(a, b)| a != b);
    assert_eq!(differ.count(), 2);
    assert_eq!(schema::n2::OLDER, schema::n2::SECTIONS);
    assert_eq!(schema::n8::OLDER, schema::n8::SECTIONS);
}

#[test]
fn a_game_saved_with_160_rows_loads_as_the_game_it_was() {
    let mut blob = vec![0u8; St::BYTES];
    for n in [0, 1, 31, 32, 159, 160] {
        let g = waiting(n);
        let len = g.encode(&mut blob).unwrap();
        let old = older(&blob[..len]);
        assert!(old.len() < len);
        let mut into = dirty();
        let armed = gx_alloc::check::arm();
        into.decode(&old).unwrap();
        assert_eq!(armed.disarm(), 0);
        assert!(*into == *g, "{n} triggers wait");
        let free = |i| zone::bit(&into.pending_free, i);
        assert!((n..store4::PENDING_ROWS).all(free));
        // Saved again it has the new table, and loads.
        let again = into.encode(&mut blob).unwrap();
        assert_eq!(again, St::BYTES);
        let mut twice = dirty();
        twice.decode(&blob[..again]).unwrap();
        assert!(*twice == *g);
    }
}

/// An older save with an undo mark open takes the marked events back after the load.
#[test]
fn an_older_save_with_a_mark_open_rolls_back() {
    let (mut g, mut d) = (waiting(160), Box::new(store4::Derived::ZERO));
    let before = g.clone();
    let m = open_mark::<Undo, (), St>(&mut *g, &()).unwrap();
    let put = Event::new(EventKind::TriggerPut, 1)
        .with_c(159)
        .with_cause(gx_state::event::emit::trig_put::DROP);
    emit::<Undo, (), St>(&mut *g, &mut *d, &mut (), &put, &[]).unwrap();
    assert!(zone::bit(&g.pending_free, 159));
    let mut blob = vec![0u8; St::MAX_BYTES];
    let len = g.encode(&mut blob).unwrap();
    let mut into = dirty();
    into.decode(&older(&blob[..len])).unwrap();
    assert!(zone::bit(&into.pending_free, 159));
    rollback::<Undo, (), St>(&mut *into, &mut *d, &mut (), m, &mut [], &[]).unwrap();
    assert!(into.pending == before.pending);
    assert!(into.pending_free == before.pending_free);
}

#[test]
fn a_table_of_any_other_length_is_refused() {
    let mut blob = vec![0u8; St::BYTES];
    let len = waiting(3).encode(&mut blob).unwrap();
    let old = older(&blob[..len]);
    let keep = dirty();
    let mut into = dirty();
    let len_at = at(&n4::OLDER, "pending") + frame::LEN;
    for bytes in [0u32, 24 * 159, 24 * 161, 24 * 216] {
        let mut b = old.clone();
        b[len_at..len_at + 4].copy_from_slice(&bytes.to_le_bytes());
        assert!(matches!(
            into.decode(&b),
            Err(CodecError::Length { found, .. }) if found == bytes
        ));
    }
    // The old rows with the new free mask are no save of either program.
    let mut b = old.clone();
    let mask = at(&n4::OLDER, "pending_free") + frame::LEN;
    b[mask..mask + 4].copy_from_slice(&32u32.to_le_bytes());
    assert!(matches!(into.decode(&b), Err(CodecError::Length { .. })));
    // A changed byte still breaks the hash.
    let mut b = old;
    let last = b.len() - 1;
    b[last] ^= 1;
    assert_eq!(into.decode(&b), Err(CodecError::Hash));
    assert!(*into == *keep, "a refused save writes nothing");
}
