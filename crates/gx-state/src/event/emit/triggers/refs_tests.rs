//! `REFS_AT` must be the byte `lki_to_bytes` writes `refs` at: the journal
//! target `LKI_REFS` names one byte of a row, so a serializer that reordered
//! the row would restore the wrong field (#391, 01's `lki.toml`).

use super::*;

#[test]
fn refs_at_is_the_refs_byte_of_the_row() {
    // 01's `lki.toml`: `old` 4 B, `new_ref` 4 B, `from`, `to`, `bits_owner`.
    assert_eq!(REFS_AT, 11);
    let l = Lki {
        refs: 0xA5,
        ..Lki::ZERO
    };
    let b = lki_to_bytes(&l);
    assert_eq!(b.get(REFS_AT).copied(), Some(0xA5));
    assert_eq!(lki_from_bytes(&b).refs, 0xA5);
}
