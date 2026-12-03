//! `gx-core::trigger::keyword::ward_life`: the life legs of a "ward - pay N
//! life" ward (CR 702.21a, 119.4).
//!
//! A [`WARD_LIFE_BASE`](super::WARD_LIFE_BASE) code holds N in its low byte.
//! Its payment is one `leg::LIFE` leg of N life, the same leg a printed "pay N
//! life" cost compiles to (`gx-compile::layout::parts::leg`): the activation
//! cost stage checks it against the payer's life total, so a payer below N
//! cannot pay and the ward counters the spell (CR 119.4).
//!
//! Design: [08-triggers.md](../../../../docs/hld/08-triggers.md).

use gx_prog::filter::Filter;
use gx_prog::spell::{Leg, leg};

/// The one leg paying `n` life (CR 119.4).
const fn life(n: u16) -> Leg {
    Leg {
        kind: leg::LIFE,
        n,
        filter: Filter::ANY,
    }
}

/// One life leg per N, `0..=15`; index `n` is the leg paying `n` life.
static LIFE_LEGS: [Leg; 16] = [
    life(0),
    life(1),
    life(2),
    life(3),
    life(4),
    life(5),
    life(6),
    life(7),
    life(8),
    life(9),
    life(10),
    life(11),
    life(12),
    life(13),
    life(14),
    life(15),
];

/// The cost legs of a ward whose cost is `n` life (CR 702.21a, 119.4): one
/// `leg::LIFE` leg of `n` life. None for `0`, which is a mana ward's code: its
/// cost is its [`Pips`](gx_prog::spell::Pips), not a leg.
pub fn legs(n: u8) -> &'static [Leg] {
    if n == 0 {
        return &[];
    }
    match LIFE_LEGS.get(usize::from(n)) {
        Some(l) => core::slice::from_ref(l),
        None => &[],
    }
}
