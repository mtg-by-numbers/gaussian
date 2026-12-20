//! `gx-core::mana::coupled::half`: a coupled entry's cost with a hybrid
//! symbol paid by either half (CR 107.4e).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Mana potential".

use gx_prog::spell::Pips;
use gx_state::event::mana;

/// The [`Coupled::half`] of two costs that differ in one typed pip: `cost`
/// pays its low four bits' type where `other` pays the type one less than its
/// high ones. 0 where they differ in any other way.
pub(crate) fn half_word(cost: &Pips, other: &Pips) -> u8 {
    let mut out = [0u8; 2];
    for (t, (&a, &b)) in (0u8..).zip(cost.iter().zip(other)) {
        let of = match (a == b, usize::from(t) < mana::TYPES) {
            (true, _) => continue,
            (false, true) if a == b + 1 => 0,
            (false, true) if b == a + 1 => 1,
            _ => return 0,
        };
        match out.get_mut(of) {
            Some(h) if *h == 0 => *h = t + 1,
            _ => return 0,
        }
    }
    match out {
        [a, b] if a > 0 && b > 0 => (a - 1) | b << 4,
        _ => 0,
    }
}

/// `cost` with its hybrid symbol paid by the other half.
pub(super) fn other_half(cost: &Pips, half: u8) -> Option<Pips> {
    let mut out = *cost;
    let to = usize::from(half >> 4).checked_sub(1)?;
    let from = out.get_mut(usize::from(half & 0xf))?;
    *from = from.checked_sub(1)?;
    *out.get_mut(to)? += 1;
    Some(out)
}
