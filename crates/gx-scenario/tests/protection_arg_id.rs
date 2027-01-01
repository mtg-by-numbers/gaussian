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
fn landwalk_arg_and_variants_agree_across_crates() {
    use gx_front::lower::mech;
    use gx_view::chars::{LANDWALK_VARIANT_SHIFT as SHIFT, landwalk_variant as lv};
    assert_eq!(
        gx_compile::layout::HEXPROOF_ARG,
        gx_view::chars::HEXPROOF_ARG
    );
    assert_eq!(
        gx_compile::layout::HEXPROOF_TYPE_ARG,
        gx_view::chars::HEXPROOF_TYPE_ARG
    );
    assert_eq!(
        gx_compile::layout::LANDWALK_ARG,
        gx_view::chars::LANDWALK_ARG
    );
    assert_eq!(mech::LANDWALK_NONBASIC, lv::NONBASIC << SHIFT);
    assert_eq!(mech::LANDWALK_LEGENDARY, lv::LEGENDARY << SHIFT);
    assert_eq!(mech::LANDWALK_SNOW, lv::SNOW << SHIFT);
    assert_eq!(mech::LANDWALK_DESERT, lv::DESERT << SHIFT);
    assert_eq!(mech::LANDWALK_SNOW_FOREST, lv::SNOW_FOREST << SHIFT);
    assert_eq!(mech::LANDWALK_SNOW_SWAMP, lv::SNOW_SWAMP << SHIFT);
    assert_eq!(mech::LANDWALK_ARTIFACT, lv::ARTIFACT << SHIFT);
}
