//! A save of an older build is refused by its schema number, before a byte of it reaches the store
//! (12 "Schema", `gx_blob::schema::HISTORY_REV`).
//!
//! `older_save/exile-permission.blob` is a four-seat game saved by the build of `HISTORY_REV` 2 while
//! a card in exile may be played until the end of its player's next turn (CR 611.2a). That build held
//! the permission's terms in the mark `0x7F58`; since `HISTORY_REV` 3 the mark names a row of the
//! program, so the old value would be read as another permission. The file holds the save with its
//! zero runs packed: `(zero bytes u32, literal length u32, literal)*`. It is never migrated.

gx_alloc::install!();

use gx_blob::StoreCodec;
use gx_blob::codec::CodecError;
use gx_state::store::n4::Store;

const PACKED: &[u8] = include_bytes!("older_save/exile-permission.blob");
/// The schema number of the build that wrote it.
const THEN: u16 = 0x7AC7;
/// Its permission: the card in exile, the mark `0x7F58`, and the value that build gave it.
const MARK: [u8; 8] = [0x03, 0x00, 0x02, 0x00, 0x58, 0x7F, 0x28, 0x80];

fn unpacked() -> Vec<u8> {
    let (mut out, mut rest) = (Vec::new(), PACKED);
    while let Some((head, tail)) = rest.split_first_chunk::<8>() {
        let n = |at: usize| u32::from_le_bytes(head[at..at + 4].try_into().expect("four bytes")) as usize;
        out.resize(out.len() + n(0), 0);
        let (literal, next) = tail.split_at(n(4));
        out.extend_from_slice(literal);
        rest = next;
    }
    assert!(rest.is_empty(), "the file ends with a literal");
    out
}

fn written(g: &Store) -> Vec<u8> {
    let mut b = vec![0; Store::MAX_BYTES];
    let n = g.encode(&mut b).expect("the store is written");
    b.truncate(n);
    b
}

#[test]
fn a_save_with_the_older_permission_mark_is_refused_whole() {
    let old = unpacked();
    assert_eq!((old.len(), &old[..4]), (80_524, &b"GXB1"[..]));
    assert_eq!(old[4..6], THEN.to_le_bytes(), "the build that wrote it");
    assert!(old.windows(8).any(|w| w == MARK), "the permission stands in the save");

    // An empty store, and one with a game in it: neither takes anything from the refused save.
    let mut running = Box::new(Store::EMPTY);
    running.seats[2].life = 17;
    for mut g in [Box::new(Store::EMPTY), running] {
        let before = written(&g);
        let refused = CodecError::Schema { found: THEN, want: Store::SCHEMA };
        assert_eq!(g.decode(&old), Err(refused));
        assert!(written(&g) == before, "the store is as it was");
    }
}
