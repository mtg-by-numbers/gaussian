//! `gx-core::control::cast::affinity`: a spell's own counted cost reductions:
//! Affinity for a card type or subtype (CR 702.41a, 702.41b, 205.3) and total
//! power of matching permanents (CR 601.2f, 118.7a).
//!
//! Walks phased-in permanents on the battlefield whose layer-2 controller is
//! `seat` and that match each counted (`flag::PER_TYPE` or `flag::PER_POWER`)
//! casting record's `per_types` mask (or layer-4 `subtype` when `per_types` is
//! 0): `+1` per matching permanent for `per_type()` and `+power` (layer-7
//! power, which may be negative, and 0 for a noncreature, CR 208.3) for
//! `per_power()`. Clamps each record's total to `0..=255` and sums
//! `pips * total` (saturating) across active records; a conditional record
//! (`flag::AT_LEAST`, "costs {1} less if you control a Wizard", CR 601.2f)
//! takes `pips` once when its total reaches `at_least`, else none.
//!
//! Cost: zero reads past one flag test when the face has no `counted()` record;
//! otherwise one `Chars` pull and one battlefield walk.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md#total-cost-6012f); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use gx_prog::casting::{Casting, MAX_PER_FACE};
use gx_prog::spell::Pips;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::zone::{self, status};
use gx_view::chars;
use gx_view::derive::{Buffer, ViewId};

use crate::control::{Ctx, GameStore, StepError};

/// The total cost reduction from every active `counted()` casting record on
/// `(card, face)` for `seat` (CR 601.2f, 118.7a, 702.41a, 702.41b), the card
/// in `slot` being the one cast: a graveyard count never counts it (CR
/// 601.2a: it is on the stack once cast, even when listed from there).
#[inline]
pub(super) fn reduction<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    (card, face): (u16, u8),
) -> Result<Pips, StepError> {
    let prog = cx.env.derive.prog;
    if !prog.has_casting() || !chars::casting_active(prog, card, face).any(|c| c.counted()) {
        return Ok([0; 8]);
    }
    count_reduction(cx, seat, slot, (card, face))
}

#[inline(never)]
fn count_reduction<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    (card, face): (u16, u8),
) -> Result<Pips, StepError> {
    let prog = cx.env.derive.prog;
    let mut records = [Casting::NONE; MAX_PER_FACE];
    let mut n = 0usize;
    for &c in chars::casting_active(prog, card, face).filter(|c| c.counted()) {
        if let Some(slot) = records.get_mut(n) {
            *slot = c;
            n += 1;
        }
    }
    cx.pull(ViewId::Chars)?;
    let v = cx.d.view();
    let r = cx.g.regions();
    let bf = zone::battlefield(r.n);
    let mut totals = [0i32; MAX_PER_FACE];
    for &si in zone::segment(r.order, r.zones, r.index, bf) {
        let Some(s) = r.slots.get(usize::from(si)) else {
            continue;
        };
        if s.status & status::PHASED_OUT != 0 {
            continue;
        }
        let Some(e) = chars::get(&v, usize::from(si)) else {
            continue;
        };
        let types = chars::types(&e);
        for (rec, total) in records.iter().zip(totals.iter_mut()).take(n) {
            // A graveyard count reads the caster's graveyard below (CR 601.2f).
            if rec.from_yard() || (e.controller() != seat && !rec.any_controller()) {
                continue;
            }
            let matches = if rec.per_types != 0 {
                types & rec.per_types != 0
            } else if rec.subtype != 0 {
                chars::has_subtype(prog, &e, rec.subtype)
            } else {
                false
            };
            if matches {
                // A noncreature counts 0: it has no power (CR 208.3).
                let delta = if rec.per_power() {
                    chars::power(&v, usize::from(si)).map_or(0, i32::from)
                } else {
                    1
                };
                *total = total.saturating_add(delta);
            }
        }
    }
    // CR 601.2f, 118.7a: "for each card of a type in your graveyard"; the card
    // being cast is on the stack by then (CR 601.2a), so it is not counted,
    // even when the listing tests it where it lies in that graveyard.
    if records.iter().take(n).any(|r| r.from_yard()) {
        let ys = zone::segment(
            r.order,
            r.zones,
            r.index,
            zone::graveyard(usize::from(seat)),
        );
        let counts_self = gx_state::mutant::on("yard-count-counts-itself");
        let yard = ys
            .iter()
            .filter(|&&si| si != slot || counts_self)
            .filter_map(|&si| chars::get(&v, usize::from(si)).map(|e| chars::types(&e)));
        // Records past `n` are `Casting::NONE` with a zero total: they add nothing.
        add_yard(yard, &records, &mut totals);
    }
    Ok(pips_of(&records, &totals))
}

/// Adds one to each graveyard-counting record's total per card of its types.
fn add_yard(yard: impl Iterator<Item = u16>, records: &[Casting], totals: &mut [i32]) {
    for types in yard {
        for (rec, total) in records.iter().zip(totals.iter_mut()) {
            if rec.from_yard() && types & rec.per_types != 0 {
                *total = total.saturating_add(1);
            }
        }
    }
}

/// The reduction each record gives for its counted total (CR 118.7a); a
/// conditional record's applies once when its total reaches the least count
/// (CR 601.2f: "if you control a Wizard").
fn pips_of(records: &[Casting], totals: &[i32]) -> Pips {
    let mut red: Pips = [0; 8];
    for (rec, &total) in records.iter().zip(totals.iter()) {
        let mut count = u8::try_from(total.clamp(0, 255)).unwrap_or(0);
        if rec.at_least() {
            let holds = count >= rec.at_least || gx_state::mutant::on("cost-condition-ignored");
            count = u8::from(holds);
        }
        if count == 0 {
            continue;
        }
        for (dst, &p) in red.iter_mut().zip(rec.pips.iter()) {
            *dst = dst.saturating_add(p.saturating_mul(count));
        }
    }
    red
}
