gx_alloc::install!();

use gx_prog::enter::Entry;

/// An entry is made and returned by value for every spell cast, most of them with nothing in it. Clearing
/// more than 2,048 bytes takes another path of `memset` that costs some 2,000 instructions more (measured
/// 12-27: 1% of a cast). A new field that holds a condition goes under one the entry has already.
#[test]
fn an_entry_is_cleared_the_short_way() {
    let size = core::mem::size_of::<Entry>();
    assert!(size <= 2_048, "{size} bytes");
}
