//! `gx-bench::real::protection`: the compiled "protection from a quality"
//! filters the real-card program serves (`Program::protection_filters`, CR
//! 702.16a), one list per compiled row.
//!
//! Each row holds the filters [`gx_compile::mech::keyword`] compiled from the
//! card's protection abilities that name a quality other than colours, and
//! the row's face carries [`gx_compile::mech::PROTECTED_BY_FILTER`]; the
//! engine reads them only for a face with that bit, on a cold path
//! (`gx_view::chars::protect`).
//!
//! Cost: a field read per asked face; the lists are built once with the
//! program and nothing is copied per event, decision or slot.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use gx_compile::layout::Row;
use gx_prog::filter::Filter;

/// The face bits `gx_compile` sets and `gx_view` tests are the same bits: the
/// compiled rows and the engine must agree (CR 702.16a).
const _: () = assert!(gx_compile::mech::PROTECTED_BY_FILTER == gx_view::chars::PROTECTION_FILTERED);
const _: () =
    assert!(gx_compile::mech::PROTECTED_FROM_EVERYTHING == gx_view::chars::PROTECTION_EVERYTHING);

/// The protection filters of card id `card`, empty for none and for an id
/// past the cards. The real-card book has one row per card, so every face
/// reads face 0's row.
pub fn filters(rows: &[Row], card: u16) -> &[Filter] {
    usize::from(card)
        .checked_sub(1)
        .and_then(|i| rows.get(i))
        .map_or(&[], |r| r.protection_filters.as_slice())
}
