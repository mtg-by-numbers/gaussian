//! The compile writes "doesn't untap during its controller's next untap step"
//! as the engine's controller-following skip-untap mark (CR 502.3, 611.2a):
//! the two crates must name the same `DESIGNATE` id.

gx_alloc::install!();

#[test]
fn skip_untap_id_is_the_engine_one() {
    assert_eq!(
        gx_compile::routine::untap_next::OBJ_SKIP_UNTAP,
        gx_core::control::combat::require::OBJ_SKIP_UNTAP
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

/// The compile writes the prepared designation (CR 723.3a) with the engine's id.
#[test]
fn prepared_id_is_the_engine_one() {
    assert_eq!(
        gx_compile::routine::prepared::OBJ_PREPARED,
        gx_core::control::combat::require::OBJ_PREPARED
    );
}

/// The compile writes monstrosity's designation (CR 701.37b) with the engine's id.
#[test]
fn monstrous_id_is_the_engine_one() {
    assert_eq!(
        gx_compile::routine::keyword_act::OBJ_MONSTROUS,
        gx_core::control::combat::require::OBJ_MONSTROUS
    );
}

/// The compile writes the Ring's two designations (CR 701.54a, 701.54d) with
/// the engine's ids.
#[test]
fn ring_ids_are_the_engine_ones() {
    assert_eq!(
        gx_compile::routine::keyword_act::RING_TEMPT_STEP,
        gx_core::control::combat::require::RING_TEMPT_STEP
    );
    assert_eq!(
        gx_compile::routine::keyword_act::RING_TEMPT_ACT,
        gx_core::control::combat::require::RING_TEMPT_ACT
    );
}

/// The compile writes connive's completion event (CR 701.50f) with the engine's id.
#[test]
fn connived_id_is_the_engine_one() {
    assert_eq!(
        gx_compile::routine::keyword_act::OBJ_CONNIVED,
        gx_core::control::combat::require::OBJ_CONNIVED
    );
}
