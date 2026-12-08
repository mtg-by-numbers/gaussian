//! Event-kind headroom (design: engine headroom, "Headroom check"): the ordinary kind
//! space keeps at least `ORDINARY_FLOOR` free ordinals, so a PR that spends the last of
//! them fails here and the space is grown in the same PR.
//!
//! The count is the spec's non-reserved `[[free]]` blocks (`event::FREE`), cross-checked
//! against `USED`, so it follows the catalogue and never a literal.
//!
//! Internal kinds (128 to 255, D5) keep at least `INTERNAL_FLOOR` free ordinals too.
//!
//! Left to later PRs, which add their floors beside this one: listened kinds (at least 4)
//! with the kind classes, and free count-`ext` bits (at least 1) with the count facet (C-1).

gx_alloc::install!();

use gx_state::event::{EventKind, FREE, USED};

/// The fewest free ordinary kinds the space may hold.
const ORDINARY_FLOOR: u32 = 4;

/// The fewest free internal kinds the space may hold.
const INTERNAL_FLOOR: u32 = 8;

/// Free ordinary kinds: the ordinals of every non-reserved `[[free]]` block.
fn free_ordinary() -> u32 {
    FREE.iter()
        .filter(|&&(_, _, reserved)| !reserved)
        .map(|&(start, end, _)| u32::from(end) - u32::from(start) + 1)
        .sum()
}

#[test]
fn free_ordinary_kinds_stay_above_the_floor() {
    let free = free_ordinary();
    assert!(
        free >= ORDINARY_FLOOR,
        "headroom: ordinary kinds: {free} free, floor {ORDINARY_FLOOR}"
    );
}

/// A free ordinal is not a defined kind.
#[test]
fn free_ordinals_are_unused() {
    for &(start, end, reserved) in FREE.iter().filter(|f| !f.2) {
        for o in start..=end {
            assert!(
                USED & (1u128 << o) == 0,
                "ordinal {o} is free (reserved {reserved}) and also a defined kind"
            );
        }
    }
}

#[test]
fn free_internal_kinds_stay_above_the_floor() {
    assert_eq!(EventKind::INTERNAL_COUNT, 1);
    let free = 256 - u32::from(EventKind::INTERNAL_FROM) - EventKind::INTERNAL_COUNT as u32;
    assert!(
        free >= INTERNAL_FLOOR,
        "headroom: internal kinds: {free} free, floor {INTERNAL_FLOOR}"
    );
}
