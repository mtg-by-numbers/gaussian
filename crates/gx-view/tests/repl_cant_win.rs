//! `qual::WON` is the "would win the game" row of a `GameOver` entry
//! (CR 104.2b, 101.2): like `qual::COMBAT` it has no cause row, so `test`
//! never passes a zone move for it; the probe reads the event's winner mask
//! instead (`gx-core::replace`).

gx_alloc::install!();

use gx_state::zone::{Cause, ZoneKind};
use gx_view::repl_index::qual;

#[test]
fn wont_has_no_cause_row() {
    assert_eq!(qual::WON, 6);
    assert!(qual::row(qual::WON).is_none());
    assert!(!qual::test(
        qual::WON,
        Cause::Destroy as u8,
        ZoneKind::Battlefield,
        ZoneKind::Graveyard
    ));
    // The unqualified row still passes every zone move.
    assert!(qual::test(
        qual::ANY,
        Cause::Destroy as u8,
        ZoneKind::Battlefield,
        ZoneKind::Graveyard
    ));
}
