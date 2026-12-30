//! The compile writes "exile ... until this leaves the battlefield" (CR
//! 610.3a) as a delayed record of the engine's own return routine: the two
//! crates must name the same routine id, subject filter and event key.

gx_alloc::install!();

use gx_compile::routine::until;

#[test]
fn until_return_ids_are_the_engine_ones() {
    assert_eq!(until::ROUTINE, gx_core::marks::routine::UNTIL_RETURN);
    assert_eq!(
        until::ROUTINE_HAND,
        gx_core::marks::routine::UNTIL_RETURN_HAND
    );
    assert_eq!(
        until::ROUTINE_TAPPED,
        gx_core::marks::routine::UNTIL_PHASE_IN_TAPPED
    );
    assert_eq!(until::SELF, gx_view::trig_index::filter::SELF);
    // CR 603.7b: once; the record hears a zone move of its source.
    assert_eq!(
        until::KEY,
        1 << 7 | gx_state::event::EventKind::ZoneMove as u16
    );
}

/// Myriad's end-of-combat exile (CR 702.116a, 603.7b): the same routine id and
/// a once-only record of the end of combat step.
#[test]
fn myriad_exile_ids_are_the_engine_ones() {
    use gx_compile::mech::myriad;
    assert_eq!(myriad::ROUTINE, gx_core::marks::routine::MYRIAD_EXILE);
    let step = u16::from(gx_core::control::step::id::END_COMBAT) + 1;
    assert_eq!(
        myriad::KEY,
        1 << 7 | gx_state::event::EventKind::StepBegin as u16 | step << 8
    );
}

/// Encore's end-step sacrifice (CR 702.141a): the engine's routine id.
#[test]
fn encore_sacrifice_id_is_the_engine_one() {
    assert_eq!(
        gx_compile::mech::encore::ROUTINE,
        gx_core::marks::routine::ENCORE_SAC
    );
}
