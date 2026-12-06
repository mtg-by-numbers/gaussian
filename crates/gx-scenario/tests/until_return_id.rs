//! The compile writes "exile ... until this leaves the battlefield" (CR
//! 610.3a) as a delayed record of the engine's own return routine: the two
//! crates must name the same routine id, subject filter and event key.

gx_alloc::install!();

use gx_compile::routine::until;

#[test]
fn until_return_ids_are_the_engine_ones() {
    assert_eq!(until::ROUTINE, gx_core::marks::routine::UNTIL_RETURN);
    assert_eq!(until::SELF, gx_view::trig_index::filter::SELF);
    // CR 603.7b: once; the record hears a zone move of its source.
    assert_eq!(
        until::KEY,
        1 << 7 | gx_state::event::EventKind::ZoneMove as u16
    );
}
