//! `gx-view::act_sets`: the permanents each seat may activate abilities of.
//!
//! Design: [05-cast-resolve.md](../../../docs/hld/05-cast-resolve.md) ("Flow");
//! [14-speed-alloc.md](../../../docs/hld/14-speed-alloc.md); byte ledger row
//! `mana_potential` in [01](../../../docs/hld/01-store-identity-zones.md).
//!
//! Two slot sets per seat, `2 x N` sets of S bits, then one u64 per set
//! (bit `k` set when the set's word `k` of 32 slots is not zero), in the
//! first [`bytes`] bytes of the `mana_potential` region (reserved for 05's
//! Hall planes, which start after them): set `seat` holds the
//! **activators**, set `N + seat` the **mana sources**. The word masks let a
//! read visit the few words that hold members, not all S/32. A slot is an activator of `seat`
//! when it is on the battlefield, `chars` says `seat` controls it in layer 2
//! (CR 613.1b), it has not lost all abilities (CR 613.1f) and the face
//! `chars::ability_face` names (none face down, a copy's copiable values)
//! has an activated ability (CR 602.1); a mana source when one of those abilities
//! is a mana ability (CR 605.1a). A phased-out permanent stays in its set:
//! the readers test `PHASED_OUT` (CR 702.26b), a store bit no `chars` field
//! carries.
//!
//! The sets are kept by `sba_cand`'s refresh, which already re-tests exactly
//! the slots whose zone, incarnation, controller or `chars` entry moved
//! (09 "Incremental behaviour"): a full refresh rebuilds every slot, any
//! other re-tests the changed ones. A reader pulls `sba_cand` first and then
//! reads [`set`]. Nothing here allocates.

use crate::chars::{self, ch_flag};
use crate::derive::{Facts, Program, View};
use gx_state::zone;

/// Activated abilities read per face (indices 0 to 7).
pub const MAX_ABILITIES: u8 = 8;

/// Bytes of the activation sets at `n` seats and `s` slots: `2 x N` sets of
/// S/8 bytes, then `2 x N` word masks of 8 bytes.
pub const fn bytes(n: usize, s: usize) -> usize {
    2 * n * (s / 8 + 8)
}

/// What slot `si` is to the seat that controls it: `(seat, mana)` when it is
/// an activator (and, with `mana`, a mana source), else `None`.
pub fn classify(
    f: &Facts<'_>,
    v: &View<'_>,
    prog: &dyn Program,
    si: usize,
) -> Option<(usize, bool)> {
    let s = f.slots.get(si)?;
    if s.zone != zone::battlefield(f.n) {
        return None;
    }
    // The face's abilities first: a vanilla permanent decodes no entry. A
    // face-down one has none (CR 708.2a); a copy has its copiable values'
    // (707.2, 613.2a); a transformed one its back face's (712.6d).
    let (card, face) = chars::ability_face(chars::copies(v.ce_orders), s, v.chars, si)?;
    let (mut any, mut mana) = (false, false);
    for i in 0..MAX_ABILITIES {
        let Some(ab) = prog.ability(card, face, i) else {
            break;
        };
        any = true;
        mana |= ab.mana;
    }
    if !any {
        return None;
    }
    let e = chars::get(v, si)?;
    let seat = usize::from(e.controller());
    (e.flags & ch_flag::LOST_ALL == 0 && seat < f.n).then_some((seat, mana))
}

/// The activation sets of one `derived`, for a refresh.
pub struct ActSets<'a> {
    bytes: &'a mut [u8],
    n: usize,
    set: usize,
}

impl<'a> ActSets<'a> {
    /// The sets in `region` at `n` seats and `s` slots; `None` when it is
    /// too short.
    pub fn new(region: &'a mut [u8], n: usize, s: usize) -> Option<Self> {
        let bytes = region.get_mut(..bytes(n, s))?;
        Some(Self {
            bytes,
            n,
            set: s / 8,
        })
    }

    /// Empties every set.
    pub fn clear(&mut self) {
        self.bytes.fill(0);
    }

    /// Writes slot `si`'s membership from [`classify`]: out of every set,
    /// then into the sets it is in.
    pub fn put(&mut self, si: usize, class: Option<(usize, bool)>) {
        for k in 0..2 * self.n {
            self.bit(k, si, false);
        }
        self.add(si, class);
    }

    /// Adds slot `si`'s membership from [`classify`] to sets it is not in
    /// yet: [`Self::put`] over empty sets, a rebuild's step.
    pub fn add(&mut self, si: usize, class: Option<(usize, bool)>) {
        if let Some((seat, mana)) = class {
            self.bit(seat, si, true);
            if mana {
                self.bit(self.n + seat, si, true);
            }
        }
    }

    fn bit(&mut self, k: usize, si: usize, on: bool) {
        let at = k * self.set + si / 8;
        let Some(b) = self.bytes.get_mut(at) else {
            return;
        };
        // Already as wanted: the word and its mask stand.
        if (*b & (1 << (si % 8)) != 0) == on {
            return;
        }
        *b ^= 1 << (si % 8);
        // The word mask follows the word (4 bytes) the bit is in.
        let w = si / 32;
        let from = k * self.set + 4 * w;
        let live = self
            .bytes
            .get(from..from + 4)
            .is_some_and(|x| x.iter().any(|&b| b != 0));
        let m = 2 * self.n * self.set + 8 * k;
        if let Some(x) = self.bytes.get_mut(m..m + 8) {
            let mut mask = u64::from_le_bytes(x.try_into().unwrap_or([0; 8]));
            mask = (mask & !(1 << w)) | u64::from(live) << w;
            x.copy_from_slice(&mask.to_le_bytes());
        }
    }
}

/// One activation set, read from a current `derived`.
#[derive(Clone, Copy)]
pub struct Set<'v> {
    bytes: &'v [u8],
    mask: u64,
}

impl Set<'_> {
    /// Bit `k` set when [`Self::word`] `k` is not zero.
    pub fn mask(&self) -> u64 {
        self.mask
    }

    /// Word `k`: bit `b` is slot `32 k + b`.
    pub fn word(&self, k: usize) -> u32 {
        self.bytes
            .get(4 * k..4 * k + 4)
            .map_or(0, |x| u32::from_le_bytes(x.try_into().unwrap_or([0; 4])))
    }

    /// The members, ascending.
    pub fn members(&self) -> impl Iterator<Item = u16> + '_ {
        let nz = self.mask;
        (0..64usize)
            .filter(move |k| nz & (1 << k) != 0)
            .flat_map(move |k| {
                let mut m = self.word(k);
                core::iter::from_fn(move || {
                    if m == 0 {
                        return None;
                    }
                    let b = m.trailing_zeros() as usize;
                    m &= m - 1;
                    Some((32 * k + b) as u16)
                })
            })
    }
}

/// `seat`'s activators (`mana` false) or mana sources (`mana` true), empty
/// for a seat past N. Current after a pull of `sba_cand`.
pub fn set<'v>(v: &View<'v>, seat: usize, mana: bool) -> Set<'v> {
    let sb = v.s / 8;
    let region: &'v [u8] = v.mana_potential;
    let none = Set {
        bytes: &[],
        mask: 0,
    };
    if seat >= v.n {
        return none;
    }
    let k = if mana { v.n + seat } else { seat };
    let m = 2 * v.n * sb + 8 * k;
    let (Some(bytes), Some(mask)) = (region.get(k * sb..(k + 1) * sb), region.get(m..m + 8)) else {
        return none;
    };
    Set {
        bytes,
        mask: u64::from_le_bytes(mask.try_into().unwrap_or([0; 8])),
    }
}
