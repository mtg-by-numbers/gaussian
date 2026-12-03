//! `gx-core::control::activate::potential::alts`: a source's cost-free mana
//! alternatives, bucketed by restriction key (CR 106.6, 106.1; 05 "Mana
//! potential").
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Mana potential".
//!
//! One permanent can serve several restriction classes: a land with `{T}: add
//! {C}` (class 0) and `{T}: add {W}` / `{T}: add {U}` (class 64) is two units,
//! one per class, because one mana unit carries one class. Per type the first
//! ability adding it names the unit's key, so abilities that share a key stay
//! one unit with every type in its mask.

use gx_prog::spell::Ability;
use gx_state::event::mana as unit;

use super::one_unit;

/// The class-and-attributes part of a unit key (`k & 0xf0ff`): the type nibble
/// is what a bucket's mask holds instead.
const REST: u16 = 0xf0ff;

/// A source's alternatives so far: their type mask, the key of the unit each
/// type adds, and whether every one of them adds a single unit.
pub(super) struct Alts {
    pub(super) mask: u8,
    keys: [u16; unit::TYPES],
    pub(super) units: bool,
}

impl Alts {
    /// Empty: no type, no key, every alternative a single unit.
    pub(super) const fn new() -> Self {
        Self {
            mask: 0,
            keys: [0; unit::TYPES],
            units: true,
        }
    }

    /// Reads one ready mana ability: a single unit adds its type under its
    /// key (the lowest-index ability adding a type names it); anything else
    /// leaves the source to its first ability.
    pub(super) fn note(&mut self, ab: &Ability<'_>) {
        match one_unit(ab).filter(|_| self.units) {
            Some(k) => {
                let t = usize::from(unit::ty(k));
                if self.mask & (1 << t) == 0
                    && let Some(key) = self.keys.get_mut(t)
                {
                    *key = k;
                }
                self.mask |= 1 << t;
            }
            None => self.units = false,
        }
    }

    /// One bucket per distinct restriction key, masked to the types that key
    /// adds; writes `(key, mask)` into `out` and returns how many. Zero when
    /// an alternative is not a single unit, or when there is no type at all.
    pub(super) fn buckets(&self, out: &mut [(u16, u8); unit::TYPES]) -> usize {
        if self.units {
            buckets(self.mask, &self.keys, out)
        } else {
            0
        }
    }
}

/// One bucket per distinct restriction key (`class` and attributes) among the
/// types in `mask`, each masked to the types that key adds: a source whose
/// abilities share one key is one unit with every type in its mask, a source
/// admitted under two classes is one unit per class. Writes `(key, mask)`
/// pairs into `out` and returns how many.
pub(crate) fn buckets(
    mask: u8,
    keys: &[u16; unit::TYPES],
    out: &mut [(u16, u8); unit::TYPES],
) -> usize {
    let mut n = 0;
    for t in 0..unit::TYPES {
        if mask & (1 << t) == 0 {
            continue;
        }
        let key = keys.get(t).copied().unwrap_or(0) & REST;
        match out
            .get_mut(..n)
            .and_then(|b| b.iter_mut().find(|b| b.0 == key))
        {
            Some(b) => b.1 |= 1 << t,
            None => {
                if let Some(dst) = out.get_mut(n) {
                    *dst = (key, 1 << t);
                }
                n += 1;
            }
        }
    }
    n
}
