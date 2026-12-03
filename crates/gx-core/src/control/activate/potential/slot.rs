//! `gx-core::control::activate::potential::slot`: single-slot admitted constant
//! mana contribution for dual-use tap-pay + mana permanents (CR 702.51a,
//! 702.126a).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Mana potential".

use gx_state::event::mana as unit;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::branch::unmerge_units;
use super::{Ctx, GameStore, mana_mask, merge_all, scan_source};
use crate::mana;

/// What admitted constant mana `slot` contributed to `potential_into` under
/// `admit`, so tap-pay affordability (`convoke::units_slow`) can skip, merge,
/// or add tap-pay units without double-counting (CR 702.51a, 702.126a).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SlotMana {
    /// Zero admitted free mana units (tap-pay may add freely).
    None,
    /// One admitted fixed unit of `key` merged into `supply.cells`.
    SingleFixed { key: u16 },
    /// One admitted flexible unit `(key, mask)` pushed into `supply.flex`.
    SingleFlex { key: u16, mask: u8 },
    /// Two or more admitted units (leave mana contribution intact).
    Multi,
}

/// Evaluates `slot`'s admitted constant mana contribution under `admit`,
/// matching `source_tracked` so callers can replace a single narrower unit
/// with a merged flexible unit without double-counting.
pub(crate) fn slot_mana<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    admit: u128,
) -> SlotMana {
    if mana_mask(cx, slot) == 0 {
        return SlotMana::None;
    }
    let Some((ab, _, n, alt)) = scan_source(cx, seat, slot, None) else {
        return SlotMana::None;
    };
    let mut bk = [(0u16, 0u8); unit::TYPES];
    let nb = alt.buckets(&mut bk);
    let same = nb == 1 && alt.mask.count_ones() == 1;
    if n >= 2 && !same && nb != 0 {
        return match bk.get(..nb) {
            Some(&[unit]) if mana::admits(admit, unit.0) => SlotMana::SingleFlex {
                key: unit.0,
                mask: unit.1,
            },
            Some(&[_]) => SlotMana::None,
            // Several classes: no single unit is the whole contribution.
            _ => SlotMana::Multi,
        };
    }
    let mut cells = [0u32; unit::CELLS];
    merge_all(&mut cells, &ab);
    let (mut total, mut single_key) = (0u32, 0u16);
    for &c in &cells {
        let cnt = u32::from(unit::count(c));
        let k = unit::key_of(c);
        if cnt != 0 && mana::admits(admit, k) {
            total = total.saturating_add(cnt);
            single_key = k;
        }
    }
    match total {
        0 => SlotMana::None,
        1 => SlotMana::SingleFixed { key: single_key },
        _ => SlotMana::Multi,
    }
}

/// Subtracts one unit of `key` from `cells`, returning `false` if absent.
pub(crate) fn unmerge_unit(cells: &mut [u32; unit::CELLS], key: u16) -> bool {
    unmerge_units(cells, key, 1)
}
