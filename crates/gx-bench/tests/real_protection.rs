//! The real-card program serves a row's compiled protection filters by card
//! id, where card id `n` is row `n - 1` and no other id reads them
//! (`Program::protection_filters`, CR 702.16a). Invented rows only.

gx_alloc::install!();

use gx_bench::real::protection;
use gx_compile::layout::Row;
use gx_prog::filter::Filter;

#[test]
fn a_rows_filters_are_served_by_card_id() {
    let mut rows = vec![Row::default(); 2];
    rows[1].protection_filters.push(Filter::ANY);
    assert_eq!(protection::filters(&rows, 2), [Filter::ANY]);
    // Card id 1 is row 0, and an id past the cards has no row at all.
    assert!(protection::filters(&rows, 1).is_empty());
    assert!(protection::filters(&rows, 3).is_empty());
    assert!(protection::filters(&rows, 0).is_empty());
}
