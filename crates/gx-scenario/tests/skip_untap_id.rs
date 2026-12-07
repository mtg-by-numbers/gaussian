//! The compile writes "doesn't untap during its controller's next untap step"
//! as the engine's per-seat skip-untap mark (CR 502.3, 701.43a): the two
//! crates must name the same `DESIGNATE` id.

gx_alloc::install!();

#[test]
fn skip_untap_id_is_the_engine_one() {
    assert_eq!(
        gx_compile::routine::untap_next::OBJ_SKIP_UNTAP,
        gx_core::control::combat::require::OBJ_EXERT
    );
}

/// The compile writes renown's designation (CR 702.112b) with the engine's id.
#[test]
fn renowned_id_is_the_engine_one() {
    assert_eq!(
        gx_compile::routine::renowned::OBJ_RENOWNED,
        gx_core::control::combat::require::OBJ_RENOWNED
    );
}
