//! A fixture test for tools/build/tests/census_data_test.py: it reads the lowered table
//! through the cache, so `one` belongs in the crate's `census_data` (`card_data` too, which
//! the fixture lists) and this tree omits it. Never compiled: it is text for the check, in a
//! tree .bazelignore keeps out of the Bazel workspace.

#[test]
fn one_reads_the_cached_table() {
    let rel = open_the_pinned_release();
    let _ = lower::verdicts(&rel);
}
