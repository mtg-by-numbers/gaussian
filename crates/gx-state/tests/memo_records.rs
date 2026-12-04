//! The two incremental-legality records: the cached per-seat `Supply` (368 B,
//! in `mana_potential`'s bytes past the activation sets) and the listing memo
//! (2,560 B, in `cast_cand`). Sizes, offsets and the region fits at both
//! layouts.
//!
//! Design: docs/hld/05-cast-resolve.md, "Incremental behaviour" (D-IL1, D-IL2);
//! docs/hld/01-store-identity-zones.md, the `mana_potential` and `cast_cand`
//! ledger rows (D8).

gx_alloc::install!();

use core::mem::{offset_of, size_of};
use gx_state::store::d05_cast_resolve::{ListingMemo, SeatSupply, listing_memo_at, seat_supply_at};
use gx_state::store::{n4, n8};

/// Bytes of the activation sets plus the face-down set at `n` seats and `s`
/// slots: the same formula as `gx_view::act_sets::bytes` (05, "Byte layout").
const fn act_sets_bytes(n: usize, s: usize) -> usize {
    3 * n * (s / 8 + 8) + 3 * s + (s / 8 + 8)
}

/// Bytes of `mana_potential` (before `cast_cand`) and of `cast_cand` (before
/// `seat_view`) at four seats: the ledger rows of 01, read off the struct.
#[test]
fn regions_are_what_01_pins() {
    let mana = offset_of!(n4::Derived, cast_cand) - offset_of!(n4::Derived, mana_potential);
    let cast = offset_of!(n4::Derived, seat_view) - offset_of!(n4::Derived, cast_cand);
    assert_eq!((mana, cast), (8_832, 10_240));
    let mana = offset_of!(n8::Derived, cast_cand) - offset_of!(n8::Derived, mana_potential);
    let cast = offset_of!(n8::Derived, seat_view) - offset_of!(n8::Derived, cast_cand);
    assert_eq!((mana, cast), (17_664, 20_480));
}

/// One cached `Supply` per seat: 368 bytes, its fields where the spec puts them.
#[test]
fn seat_supply_is_368_bytes() {
    assert_eq!(size_of::<SeatSupply>(), 368);
    assert_eq!(SeatSupply::SIZE, 368);
    assert_eq!(seat_supply_at::KEY, 0);
    assert_eq!(seat_supply_at::FLAGS, 4);
    assert_eq!(seat_supply_at::CELLS, 8);
    assert_eq!(seat_supply_at::FLEX_KEYS, 56);
    assert_eq!(seat_supply_at::FLEX_MASKS, 136);
    assert_eq!(seat_supply_at::FLEX_COUNTS, 176);
    assert_eq!(seat_supply_at::FLEX_LEN, 216);
    assert_eq!(seat_supply_at::MULTI_LEN, 217);
    assert_eq!(seat_supply_at::MULTI_COUNT, 218);
    assert_eq!(seat_supply_at::MULTI_N_ALTS, 226);
    assert_eq!(seat_supply_at::MULTI_ALT_KEY, 234);
    assert_eq!(seat_supply_at::MULTI_ALT_AMT, 298);
    assert_eq!(seat_supply_at::MULTI_ALT_MASK, 330);
    assert_eq!(seat_supply_at::SIZE, 368);
}

/// One listing memo per seat: 2,560 bytes, 636 action codes after a 16-byte header.
#[test]
fn listing_memo_is_2560_bytes() {
    assert_eq!(size_of::<ListingMemo>(), 2560);
    assert_eq!(ListingMemo::SIZE, 2560);
    assert_eq!(listing_memo_at::KEY, 0);
    assert_eq!(listing_memo_at::FLAGS, 4);
    assert_eq!(listing_memo_at::N_MANA, 6);
    assert_eq!(listing_memo_at::N_CAST, 8);
    assert_eq!(listing_memo_at::N_ACT, 10);
    assert_eq!(listing_memo_at::CODES, 16);
    assert_eq!(listing_memo_at::SIZE, 2560);
    assert_eq!((listing_memo_at::SIZE - listing_memo_at::CODES) / 4, 636);
}

/// Both records fit bytes the regions already reserve: `derived` does not grow
/// (D-IL1, D-IL2).
#[test]
fn both_fit_their_regions() {
    let mana4 = offset_of!(n4::Derived, cast_cand) - offset_of!(n4::Derived, mana_potential);
    let cast4 = offset_of!(n4::Derived, seat_view) - offset_of!(n4::Derived, cast_cand);
    let mana8 = offset_of!(n8::Derived, cast_cand) - offset_of!(n8::Derived, mana_potential);
    let cast8 = offset_of!(n8::Derived, seat_view) - offset_of!(n8::Derived, cast_cand);
    assert_eq!(act_sets_bytes(n4::N, n4::S), 3_064);
    assert_eq!(act_sets_bytes(n8::N, n8::S), 8_040);
    for (n, s, mana_region, cast_region) in
        [(n4::N, n4::S, mana4, cast4), (n8::N, n8::S, mana8, cast8)]
    {
        let supply = size_of::<SeatSupply>() * n;
        let memo = size_of::<ListingMemo>() * n;
        assert!(
            act_sets_bytes(n, s) + supply <= mana_region,
            "{n} seats: {} + {supply} > {mana_region}",
            act_sets_bytes(n, s)
        );
        assert_eq!(
            memo, cast_region,
            "{n} seats: the memos must fill cast_cand exactly"
        );
    }
}
