//! `gx-core::control::activate::potential::slot`: single-slot admitted constant
//! mana contribution for dual-use tap-pay + mana permanents (CR 702.51a,
//! 702.126a).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Mana potential".

use gx_prog::spell::Ability;
use gx_state::event::mana as unit;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::chars;
use gx_view::derive::Buffer;

use super::alts::Alts;
use super::branch::unmerge_units;
use super::{Ctx, GameStore, MAX_ABILITIES, StepError, chosen_ty, free, mana_mask, merge_all};
use crate::control::activate::{SLOT_WORDS, costs, try_ready};
use crate::mana::{self, Supply};

/// The card and face whose abilities the permanent in `slot` has (as
/// `activate::ability_of` reads them), read once per source.
fn face_of<G: GameStore, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn gx_view::derive::Program,
    slot: u16,
) -> Option<(u16, u8)> {
    let s = g.regions().slots.get(slot as usize).copied()?;
    let v = d.view();
    chars::ability_face(prog, chars::copies(v.ce_orders), &s, v.chars, slot.into())
}

/// Whether ability `ab` of `slot` is one the set `lost` bars: a sacrifice of
/// a source a chosen cost leg needs (its other abilities still count).
pub(super) fn lost_ab(lost: Option<&[u32; SLOT_WORDS]>, slot: u16, ab: &Ability<'_>) -> bool {
    lost.is_some_and(|l| {
        l.get(usize::from(slot) / 32)
            .is_some_and(|w| w & (1 << (slot % 32)) != 0)
    }) && costs::sacrifices_self(ab)
}

/// One source's share of `potential` when the program has flexible
/// sources. The face is read once; `ready` runs once per `{T}` shape for the
/// abilities with no target and instant timing (the answer then depends on
/// the `{T}` part alone). A sorcery-timed or targeted one is asked on its
/// own and leaves the cache as it was.
pub(super) fn source<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    lost: Option<&[u32; SLOT_WORDS]>,
    s: &mut Supply,
) -> Result<(), StepError> {
    let _ = source_tracked(cx, seat, slot, lost, s)?;
    Ok(())
}

/// What `source_tracked` contributed to the supply for one slot.
pub(super) enum SourceKind {
    None,
    Flex,
    Multi,
    Fixed { ab_idx: u8, single_sac: bool },
}

/// Scans `slot`'s ready cost-free mana abilities, returning the first ready
/// ability, its index, the count of ready cost-free abilities, and the
/// single-unit alternatives accumulator.
pub(super) fn scan_source<'e, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, 'e, J, L, G, C>,
    seat: u8,
    slot: u16,
    lost: Option<&[u32; SLOT_WORDS]>,
) -> Result<Option<(Ability<'e>, u8, u8, Alts)>, StepError> {
    let prog = cx.env.derive.prog;
    let Some((card, face)) = face_of(cx.g, &*cx.d, prog, slot) else {
        return Ok(None);
    };
    let (mut first, mut first_idx, mut n) = (None, 0u8, 0u8);
    // CR 607.2, 106.1: the colour the source chose, which a `CHOSEN` mana
    // word resolves to; `NO_TYPE` (no choice) makes such a word add nothing.
    let chosen = chosen_ty(cx, slot);
    let want = mana_mask(cx, slot)?;
    let mut alt = Alts::new();
    // `try_ready` by `{T}` part: untapped-only and not.
    let mut ok: [Option<bool>; 2] = [None; 2];
    for i in 0..MAX_ABILITIES {
        if want & (1 << i) == 0 {
            continue;
        }
        let Some(ab) = prog.ability(card, face, i) else {
            break;
        };
        if !free(&ab) || !ab.mana || lost_ab(lost, slot, &ab) {
            continue;
        }
        let k = usize::from(ab.tap);
        // The cache holds the answer for an instant-speed, targetless
        // ability only; any other ability neither reads nor writes it.
        // An identity ability's answer is its own (CR 903.4), and a
        // restriction reads the board, so it is asked on its own too
        // (CR 602.5: a restricted mana ability is still a mana ability).
        let plain = ab.effect.targets.is_empty()
            && ab.effect.timing == gx_prog::spell::Timing::Instant
            && ab.identity == 0
            && !ab
                .costs
                .iter()
                .any(|l| l.kind == gx_prog::spell::leg::REQUIRES_CONTROL);
        let r = match ok.get(k).copied().flatten().filter(|_| plain) {
            Some(r) => r,
            None => {
                let r = try_ready(cx, seat, slot, &ab, true)?;
                if let (true, Some(o)) = (plain, ok.get_mut(k)) {
                    *o = Some(r);
                }
                r
            }
        };
        if !r {
            continue;
        }
        n += 1;
        // A source's units are read only once it has a second ability, so
        // a one-ability source costs what it did before (no decode).
        match (n, first) {
            (1, _) => {
                first = Some(ab);
                first_idx = i;
            }
            (2, Some(f)) => {
                alt.note(cx, seat, &f, chosen);
                alt.note(cx, seat, &ab, chosen);
            }
            _ => alt.note(cx, seat, &ab, chosen),
        }
    }
    Ok(first.map(|f| (f, first_idx, n, alt)))
}

/// The `(key, mask)` flexible unit `slot` produces when it qualifies for
/// `Flex`, or `Ok(None)` otherwise (shared with [`source_tracked`] so
/// `SlotPot::without_slot` decrements the exact bucket `add_source` bumped).
pub(super) fn flex_unit_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    lost: Option<&[u32; SLOT_WORDS]>,
) -> Result<Option<(u16, u8)>, StepError> {
    let Some((_, _, n, alt)) = scan_source(cx, seat, slot, lost)? else {
        return Ok(None);
    };
    let mut bk = [(0u16, 0u8); unit::TYPES];
    // A source whose abilities share one key is one unit (its mask holds every
    // type); one admitted under two classes is several, which `SlotPot`
    // rebuilds instead of removing.
    Ok((n >= 2 && alt.mask.count_ones() > 1 && alt.buckets(&mut bk) == 1).then(|| bk[0]))
}

/// Like [`source`], returning what `slot` contributed to `s`.
pub(super) fn source_tracked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    lost: Option<&[u32; SLOT_WORDS]>,
    s: &mut Supply,
) -> Result<SourceKind, StepError> {
    let Some((ab, first_idx, n, alt)) = scan_source(cx, seat, slot, lost)? else {
        return Ok(SourceKind::None);
    };
    // CR 607.2, 106.1: the colour the source chose, for a `CHOSEN` mana word.
    let chosen = chosen_ty(cx, slot);
    if n >= 2 {
        let mut bk = [(0u16, 0u8); unit::TYPES];
        let nb = alt.buckets(&mut bk);
        // Every alternative the same one unit: the first is exact.
        let same = nb == 1 && alt.mask.count_ones() == 1;
        if !same {
            // Single restriction key, all one-unit: cheapest exact bucket (`I444b`).
            if nb == 1 {
                if let Some(units) = bk.get(..1)
                    && s.flex.push_buckets(units)
                {
                    return Ok(SourceKind::Flex);
                }
            } else if let Some((keys, amts)) = alt.multi_alts() {
                if let (&[k], &[a]) = (keys, amts) {
                    // All alternatives share one key: the largest amount dominates.
                    mana::merge(&mut s.cells, unit::word(k, a));
                    return Ok(SourceKind::Fixed {
                        ab_idx: first_idx,
                        single_sac: false,
                    });
                }
                if s.multi.push(keys, amts) {
                    return Ok(SourceKind::Multi);
                }
            } else if nb > 1
                && let Some(units) = bk.get(..nb)
                && s.flex.push_buckets(units)
            {
                return Ok(SourceKind::Flex);
            }
            cx.env.mana_approx = cx.env.mana_approx.saturating_add(1);
        }
    }
    merge_all(cx, &mut s.cells, &ab, seat, chosen);
    Ok(SourceKind::Fixed {
        ab_idx: first_idx,
        single_sac: n == 1 && costs::sacrifices_self(&ab),
    })
}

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
) -> Result<SlotMana, StepError> {
    if mana_mask(cx, slot)? == 0 {
        return Ok(SlotMana::None);
    }
    let Some((ab, _, n, alt)) = scan_source(cx, seat, slot, None)? else {
        return Ok(SlotMana::None);
    };
    if n >= 2 {
        let mut bk = [(0u16, 0u8); unit::TYPES];
        let nb = alt.buckets(&mut bk);
        let same = nb == 1 && alt.mask.count_ones() == 1;
        if !same {
            if nb == 1 {
                return Ok(match bk.first().copied() {
                    Some(u) if mana::admits(admit, u.0) => SlotMana::SingleFlex {
                        key: u.0,
                        mask: u.1,
                    },
                    _ => SlotMana::None,
                });
            }
            if let Some((keys, _)) = alt.multi_alts() {
                return Ok(if keys.iter().any(|&k| mana::admits(admit, k)) {
                    SlotMana::Multi
                } else {
                    SlotMana::None
                });
            }
            if nb > 1 {
                return Ok(SlotMana::Multi);
            }
        }
    }
    let mut cells = [0u32; unit::CELLS];
    let chosen = chosen_ty(cx, slot);
    merge_all(cx, &mut cells, &ab, seat, chosen);
    let (mut total, mut single_key) = (0u32, 0u16);
    for &c in &cells {
        let cnt = u32::from(unit::count(c));
        let k = unit::key_of(c);
        if cnt != 0 && mana::admits(admit, k) {
            total = total.saturating_add(cnt);
            single_key = k;
        }
    }
    Ok(match total {
        0 => SlotMana::None,
        1 => SlotMana::SingleFixed { key: single_key },
        _ => SlotMana::Multi,
    })
}

/// Subtracts one unit of `key` from `cells`, returning `false` if absent.
pub(crate) fn unmerge_unit(cells: &mut [u32; unit::CELLS], key: u16) -> bool {
    unmerge_units(cells, key, 1)
}
