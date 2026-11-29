//! The end of a game is state (REVIEW F11): the seat header's `winners` byte
//! and `game_over` flag hold `GameOver`'s result (CR 104.2, 104.4a), and
//! `verify` maps every mutable header byte to the facet that owns it.
//!
//! Design: docs/hld/01-store-identity-zones.md "store header";
//! docs/hld/layouts/13-seat-header.toml; 03 "Dirty bits" (D11).

gx_alloc::install!();

use gx_state::event::facet;
use gx_state::event::verify::{GAME_OVER, header_facets, header_range_facets};
use gx_state::store::n4;

/// Setting the winners and the `game_over` flag dirties `GAME` only; the
/// left-seat byte and `active_left` stay `SEAT_STATUS`; `format` is
/// `GameSetup`'s byte, so `GAME` (merge 2: ledger v2 had `ALL`, which no live
/// kind's write-set may hold, since it carries the reserved facets).
#[test]
fn game_over_and_winners_are_the_game_facet() {
    let armed = gx_alloc::check::arm();
    let a = n4::Store::EMPTY.header();
    let mut b = a;
    b.seat_fields[5] = 0b0100;
    b.seat_fields[7] |= GAME_OVER;
    assert_eq!(header_facets(&a, &b), facet::GAME);
    let mut c = a;
    c.seat_fields[7] |= 1;
    assert_eq!(header_facets(&a, &c), facet::SEAT_STATUS);
    let mut f = a;
    f.seat_fields[6] = 3;
    assert_eq!(header_facets(&a, &f), facet::GAME);
    assert_eq!(armed.disarm(), 0);
}

/// Byte ranges agree with the field compare, and cover the header up to its
/// 8-byte reserve (bytes 48 to 55: day and night, options, planar
/// controller, nest depth, markers).
#[test]
fn every_mutable_header_byte_has_its_facet() {
    assert_eq!(header_range_facets(5, 1), facet::GAME);
    assert_eq!(header_range_facets(6, 1), facet::GAME);
    assert_eq!(header_range_facets(7, 1), facet::SEAT_STATUS | facet::GAME);
    assert_eq!(header_range_facets(48, 1), facet::DESIGNATION);
    assert_eq!(header_range_facets(49, 1), facet::TEAM);
    assert_eq!(header_range_facets(50, 1), facet::TURN);
    assert_eq!(header_range_facets(51, 1), facet::NEST);
    assert_eq!(header_range_facets(52, 4), facet::MARKERS);
    for off in 0..56 {
        assert_ne!(header_range_facets(off, 1), 0, "header byte {off}");
    }
    assert_eq!(
        header_range_facets(56, 8),
        0,
        "the reserve is never written"
    );
}
