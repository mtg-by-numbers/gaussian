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
    // "Your next untap step" (CR 109.5).
    assert_eq!(
        gx_compile::routine::untap_next::OBJ_SKIP_YOUR_UNTAP,
        gx_core::control::combat::require::OBJ_SKIP_YOUR_UNTAP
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

/// The compile writes the harnessed designation (CR 701.64a) with the engine's id.
#[test]
fn harnessed_id_is_the_engine_one() {
    assert_eq!(
        gx_compile::routine::keyword_act::OBJ_HARNESSED,
        gx_core::control::combat::require::OBJ_HARNESSED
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

/// Every `DESIGNATE` id that takes an object means one thing: the ids are
/// written in two crates, and a repeat would run the wrong designation.
#[test]
fn object_designation_ids_are_distinct() {
    use gx_core::control::combat::require as r;
    let ids = [
        r::OBJ_SUSPECT,
        r::OBJ_EXERT,
        r::OBJ_MONSTROUS,
        r::OBJ_RENOWNED,
        r::OBJ_SKIP_UNTAP,
        r::OBJ_PREPARED,
        r::OBJ_CONNIVED,
        r::OBJ_CREWED,
        r::OBJ_SADDLED,
        r::OBJ_HARNESSED,
        r::OBJ_SKIP_YOUR_UNTAP,
        gx_prog::enter::DESIGNATE_EXPLORED,
        gx_prog::enter::DESIGNATE_AMASSED,
        gx_prog::enter::DESIGNATE_PROLIFERATED,
        gx_prog::enter::DESIGNATE_UNTAP_SKIP,
        gx_prog::enter::DESIGNATE_ACT,
    ];
    let set: std::collections::BTreeSet<u8> = ids.into_iter().collect();
    assert_eq!(set.len(), ids.len(), "{ids:?}");
}

/// A program records an act of a player with the number that the engine's event has.
#[test]
fn recorded_acts_have_the_engine_numbers() {
    use gx_state::event::emit::act_kind;
    use gx_prog::enter::acts;
    for (ours, engine) in [
        (acts::ROLLED, act_kind::ROLLED),
        (acts::SEARCHED, act_kind::SEARCHED),
        (acts::DISCOVERED, act_kind::DISCOVERED),
        (acts::EVOLVED, act_kind::EVOLVED),
        (acts::INVESTIGATED, act_kind::INVESTIGATED),
        (acts::WON_CLASH, act_kind::WON_CLASH),
        (acts::GAVE_GIFT, act_kind::GAVE_GIFT),
        (acts::CHOSE_BEARER, act_kind::CHOSE_BEARER),
    ] {
        assert_eq!(ours, engine);
        assert!(act_kind::recorded(ours));
    }
    use gx_prog::spell::designated::{MONARCH, RENOWNED};
    assert_eq!(MONARCH, gx_state::event::designation::MONARCH);
    assert_eq!(RENOWNED, gx_state::facts::id::RENOWNED);
    assert!(!act_kind::recorded(act_kind::CREWS));
    assert!(act_kind::recorded(act_kind::ROLLED) && !act_kind::recorded(act_kind::PROLIFERATED));
}

/// The compile writes the saddled designation (CR 702.171b) with the engine's id.
#[test]
fn saddled_id_is_the_engine_one() {
    assert_eq!(
        gx_compile::routine::keyword_act::OBJ_SADDLED,
        gx_core::control::combat::require::OBJ_SADDLED
    );
}
