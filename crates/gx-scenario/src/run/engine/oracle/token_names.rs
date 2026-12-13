//! The printed names of one token's faces (CR 111.4).

use gx_bench::real::RealBook;
use gx_view::ce::part::Program;
use std::collections::BTreeMap;

/// Adds the name id of token `id`'s front face and, for a transforming token,
/// of its back row, which has a name id of its own (CR 111.10i).
pub(super) fn add(
    book: &RealBook,
    id: u16,
    f: &gx_compile::tokens::Face,
    out: &mut BTreeMap<u32, String>,
) {
    // An emblem has no name (CR 114.3); it takes a row's number all the same.
    if f.emblem {
        return;
    }
    let faces = std::iter::once(&f.name).chain(f.back.iter().map(|b| &b.name));
    for (face, name) in faces.enumerate() {
        out.entry(book.face(id, face as u8).name)
            .or_insert_with(|| name.clone());
    }
}
