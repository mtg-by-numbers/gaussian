//! Automatic payment through a source that costs mana (CR 601.2g, 605.3a; 05
//! "Automatic payment"): what it pays with, and that it asks the board once, not
//! once for every set of lands it could float first. The work is counted in
//! printed abilities read.

use super::*;

/// The abilities read while `{G}` is paid from `basins` colourless sources and
/// "`{1}`, `{T}`: any colour": the colours before green come first and cannot
/// pay. The payment is the lowest basin, then the prism.
fn reads(basins: usize) -> u32 {
    reads_with(basins, false)
}

/// [`reads`] in a game with, or without, a card that has a "tapped for mana"
/// trigger. None is on the battlefield.
fn reads_with(basins: usize, mana_trigger: bool) -> u32 {
    let mut cards = vec![BASIN; basins];
    cards.push(TAP_PRISM);
    let mut w = World::prisms(cost_of(0, 0, 0, 1, 0), &cards);
    w.book.mana_trigger.set(mana_trigger);
    let d = w.offered().expect("offered");
    let at = w.find(&d, class::CAST).unwrap();
    w.book.reads.set(0);
    let armed = gx_alloc::check::arm();
    let next = decision(w.apply(&d, at));
    let n = w.book.reads.get();
    assert_eq!(armed.disarm(), 0);
    assert!(w.committed(&next, d.seat), "paid by the rule");
    for k in 0..basins as u32 {
        assert_eq!(w.tapped(src(d.seat, k)), k == 0, "basin {k} of {basins}");
    }
    assert!(w.tapped(src(d.seat, basins as u32)));
    n
}

/// Four times the lands cost about four times the work, not sixteen times.
#[test]
fn a_wide_board_is_asked_once_for_a_source_of_any_colour() {
    let (few, many) = (reads(3), reads(12));
    assert!(many <= 5 * few, "{few} reads with 3 lands, {many} with 12");
}

/// CR 601.2g, 605.3a: `{R}{R}` from `{R}`, two `{C}` and a "`{1}`: any colour,
/// once each turn" source. A colourless source pays the filter, the filter
/// makes the second `{R}`; the third stays untapped, nothing floats.
#[test]
fn autopay_pays_the_filter_with_a_source_not_the_colour() {
    let mut w = World::prisms(cost_of(0, 0, 2, 0, 0), &[STONE, BASIN, BASIN, ONCE_PRISM]);
    let armed = gx_alloc::check::arm();
    let (next, seat) = w.cast().expect("offered");
    assert_eq!(armed.disarm(), 0);
    assert!(w.committed(&next, seat), "paid by the rule, not asked");
    assert_eq!(w.pool_units(usize::from(seat)), 0);
    assert!(w.tapped(src(seat, 1)) ^ w.tapped(src(seat, 2)), "one basin pays");
}

/// A `{1}, {T}, pay 1 life` source beside two basins pays `{R}{1}`, and the
/// life is paid (CR 118.3, 119.4).
#[test]
fn autopay_pays_a_filter_that_costs_life() {
    let mut w = World::prisms(cost_of(0, 0, 1, 0, 1), &[BASIN, BASIN, BLOOD_PRISM]);
    let (next, seat) = w.cast().expect("offered");
    assert!(w.committed(&next, seat));
    assert_eq!(w.g.seats[usize::from(seat)].life, 19);
}

/// `{1}, {T}: add {U}{R}` beside a basin pays `{U}{R}`; the once-each-turn
/// filter makes one mana, so two `{G}` from a basin and it are not offered.
#[test]
fn autopay_pays_two_colours_and_the_listing_stops_at_a_use() {
    let mut w = World::prisms(cost_of(0, 1, 1, 0, 0), &[BASIN, TWIN_LENS]);
    let (next, seat) = w.cast().expect("offered");
    assert!(w.committed(&next, seat));
    let mut w = World::prisms(cost_of(0, 0, 0, 2, 0), &[BASIN, BASIN, ONCE_PRISM]);
    assert!(w.offered().is_none());
}

/// CR 106.12a, 605.1b: a card with a "tapped for mana" trigger that is not in
/// play adds nothing, so no source is read a second time for it.
#[test]
fn a_mana_trigger_out_of_play_costs_no_second_walk() {
    assert_eq!(reads_with(12, true), reads_with(12, false));
}
