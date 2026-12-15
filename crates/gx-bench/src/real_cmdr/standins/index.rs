//! Pre-bucketed candidate index and bitset-backed picker for [`super::Stock`].
//!
//! Keeps candidate selection mathematically identical to a linear scan over
//! `stock.cands` (which is sorted by Oracle id) while avoiding O(|stock|) scans
//! and `BTreeSet<String>` lookups per blocked card.

use super::{Cand, Facts, Stock, role, structural_mismatch};

/// Pre-bucketed indices over [`Stock::cands`] (legal candidates only, in
/// ascending candidate-index / Oracle-id order).
pub(super) struct StockIndex {
    /// Legal legendary creatures grouped by exact 5-bit colour identity (`0..32`).
    legends_by_id: [Vec<u32>; 32],
    /// Legal candidates grouped by `(primary.unwrap_or(8), identity & 31)`.
    by_primary_id: [[Vec<u32>; 32]; 9],
}

impl StockIndex {
    pub(super) fn build(cands: &[Cand]) -> Self {
        let mut legends_by_id: [Vec<u32>; 32] = core::array::from_fn(|_| Vec::new());
        let mut by_primary_id: [[Vec<u32>; 32]; 9] =
            core::array::from_fn(|_| core::array::from_fn(|_| Vec::new()));
        for (idx, c) in cands.iter().enumerate() {
            if !c.legal {
                continue;
            }
            let i = idx as u32;
            let id_slot = usize::from(c.identity & 31);
            if c.legend {
                legends_by_id[id_slot].push(i);
            }
            let p_slot = c.primary.unwrap_or(8).min(8);
            by_primary_id[p_slot][id_slot].push(i);
        }
        Self {
            legends_by_id,
            by_primary_id,
        }
    }
}

#[inline]
pub(super) fn is_used(bits: &[u64], idx: usize) -> bool {
    bits.get(idx >> 6)
        .is_some_and(|w| w & (1u64 << (idx & 63)) != 0)
}

#[inline]
pub(super) fn set_used(bits: &mut [u64], idx: usize) {
    if let Some(w) = bits.get_mut(idx >> 6) {
        *w |= 1u64 << (idx & 63);
    }
}

type CandScore = (bool, u8, u8, u8, u8);

#[inline]
fn score_cand(c: &Cand, facts: Facts, commander: bool, want_fn: u16) -> CandScore {
    let mv_diff = c.mana_value.abs_diff(facts.mana_value);
    let struct_miss = if commander {
        0
    } else {
        structural_mismatch(facts.primary, c.role, facts.role)
    };
    let overlap = (c.role & want_fn).count_ones() as u8;
    let role_tier = if commander || want_fn == 0 || (overlap > 0 && mv_diff <= 2) {
        0u8
    } else if overlap > 0 {
        1u8
    } else {
        2u8
    };
    (
        c.avoid,
        struct_miss,
        role_tier,
        mv_diff,
        16u8.saturating_sub(overlap),
    )
}

/// The compiling card index standing in for a card of `facts` inside `bound`
/// (exactly `bound` for a commander), not in `used_bits`: ties go to lowest
/// candidate index (Oracle-id order).
pub(super) fn pick_indexed(
    stock: &Stock,
    facts: Facts,
    bound: u8,
    commander: bool,
    used_bits: &[u64],
) -> Option<usize> {
    let want_fn = facts.role & role::FUNCTIONAL;
    let mut best: Option<(CandScore, usize)> = None;
    let mut consider = |idx: usize| {
        let c = &stock.cands[idx];
        let key = score_cand(c, facts, commander, want_fn);
        if best.is_none_or(|(bk, bi)| key < bk || (key == bk && idx < bi)) {
            best = Some((key, idx));
        }
    };
    if commander {
        if facts.identity > 31 {
            return None;
        }
        for &idx in &stock.index.legends_by_id[usize::from(facts.identity)] {
            let idx = idx as usize;
            if !is_used(used_bits, idx) {
                consider(idx);
            }
        }
        return best.map(|(_, idx)| idx);
    }
    let p_slot = facts.primary.unwrap_or(8).min(8);
    let b = bound & 31;
    let mut sub = b;
    loop {
        for &idx in &stock.index.by_primary_id[p_slot][usize::from(sub)] {
            let idx = idx as usize;
            let c = &stock.cands[idx];
            if !((facts.primary != Some(0) && !c.typed) || c.produces & !bound == 0) {
                continue;
            }
            if !c.basic && is_used(used_bits, idx) {
                continue;
            }
            consider(idx);
        }
        if sub == 0 {
            break;
        }
        sub = (sub - 1) & b;
    }
    best.map(|(_, idx)| idx)
}
