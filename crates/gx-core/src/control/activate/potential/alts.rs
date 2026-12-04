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
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::branch::{branched_const, one_unit_branched};
use super::{Ctx, GameStore, SingleAdd, single_add};
use crate::mana::ALTS;

/// The class-and-attributes part of a unit key (`k & 0xf0ff`): the type nibble
/// is what a bucket's mask holds instead.
const REST: u16 = 0xf0ff;

/// A source's alternatives so far: single-unit flex tracking (`mask`, `keys`,
/// `units`) and constant single-word multi-unit tracking (`m_keys`, `m_amts`,
/// `m_n`, `exact`).
pub(super) struct Alts {
    pub(super) mask: u8,
    keys: [u16; unit::TYPES],
    pub(super) units: bool,
    m_keys: [u16; ALTS],
    m_amts: [u8; ALTS],
    m_n: u8,
    pub(super) exact: bool,
}

impl Alts {
    /// Empty: no type, no key, every alternative a single unit and exact.
    pub(super) const fn new() -> Self {
        Self {
            mask: 0,
            keys: [0; unit::TYPES],
            units: true,
            m_keys: [0; ALTS],
            m_amts: [0; ALTS],
            m_n: 0,
            exact: true,
        }
    }

    fn record_unit(&mut self, k: u16) {
        let t = usize::from(unit::ty(k));
        if self.mask & (1 << t) == 0
            && let Some(key) = self.keys.get_mut(t)
        {
            *key = k;
        }
        self.mask |= 1 << t;
    }

    /// Inserts `(key, amt)` into `(m_keys, m_amts)` kept sorted by `key` so
    /// identical alternative sets bucket together regardless of ability order.
    /// Two abilities with the same key keep the larger amount; exceeding
    /// [`ALTS`] distinct keys clears `exact`.
    fn record_multi(&mut self, key: u16, amt: u8) {
        let n = usize::from(self.m_n);
        let mut pos = n;
        for i in 0..n {
            let Some(&cur) = self.m_keys.get(i) else {
                break;
            };
            if cur == key {
                if let Some(a) = self.m_amts.get_mut(i)
                    && amt > *a
                {
                    *a = amt;
                }
                return;
            }
            if cur > key {
                pos = i;
                break;
            }
        }
        if n >= ALTS {
            self.exact = false;
            return;
        }
        for i in (pos..n).rev() {
            if let (Some(&pk), Some(&pa)) = (self.m_keys.get(i), self.m_amts.get(i))
                && let (Some(dk), Some(da)) =
                    (self.m_keys.get_mut(i + 1), self.m_amts.get_mut(i + 1))
            {
                *dk = pk;
                *da = pa;
            }
        }
        if let (Some(dk), Some(da)) = (self.m_keys.get_mut(pos), self.m_amts.get_mut(pos)) {
            *dk = key;
            *da = amt;
            self.m_n += 1;
        } else {
            self.exact = false;
        }
    }

    /// Reads one ready mana ability into both single-unit and multi-unit
    /// trackers in a single op pass.
    pub(super) fn note<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        ab: &Ability<'_>,
        chosen: u8,
    ) {
        match single_add(ab, chosen) {
            SingleAdd::Const(k, amt) => {
                if amt == 1 && self.units {
                    self.record_unit(k);
                } else {
                    self.units = false;
                }
                if self.exact {
                    self.record_multi(k, amt);
                }
            }
            SingleAdd::Branched => {
                // CR 605.3a: a proved arm that is one typed constant is that
                // constant, at its amount (two units for "add two instead").
                if let Some((k, amt)) = branched_const(cx, ab, seat, chosen) {
                    if amt == 1 && self.units {
                        self.record_unit(k);
                    } else {
                        self.units = false;
                    }
                    if self.exact {
                        self.record_multi(k, amt);
                    }
                    return;
                }
                self.exact = false;
                if self.units {
                    match one_unit_branched(cx, ab, seat, chosen) {
                        Some(k) => self.record_unit(k),
                        None => self.units = false,
                    }
                }
            }
            SingleAdd::Other => {
                self.units = false;
                self.exact = false;
            }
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

    /// The recorded `(keys, amounts)` slices when every noted ability was one
    /// unbranched constant `ADD_MANA` word and at most [`ALTS`] distinct keys
    /// appeared.
    pub(super) fn multi_alts(&self) -> Option<(&[u16], &[u8])> {
        let n = usize::from(self.m_n);
        if !self.exact || n == 0 || n > ALTS {
            return None;
        }
        Some((self.m_keys.get(..n)?, self.m_amts.get(..n)?))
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
