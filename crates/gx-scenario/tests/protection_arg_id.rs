//! The compile writes a granted "protection from a colour" as an
//! `AddKeywords` part with the colours in its argument (CR 702.16a, 613.1f):
//! the two crates must place them at the same bit.

gx_alloc::install!();

#[test]
fn protection_arg_is_the_view_one() {
    assert_eq!(
        gx_compile::layout::PROTECTION_ARG,
        gx_view::chars::PROTECTION_ARG
    );
}

#[test]
fn landwalk_arg_is_the_view_one() {
    assert_eq!(
        gx_compile::layout::LANDWALK_ARG,
        gx_view::chars::LANDWALK_ARG
    );
}
