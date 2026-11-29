//! A crate whose one doctest is wrong.

/// Adds one.
///
/// ```
/// assert_eq!(gx_fixture_doctest::inc(1), 3);
/// ```
pub fn inc(x: u32) -> u32 {
    x + 1
}
