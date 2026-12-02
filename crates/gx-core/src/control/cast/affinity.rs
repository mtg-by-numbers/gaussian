//! `gx-core::control::cast::affinity`: Affinity for a card type (CR 702.41a, 702.41b).
//!
//! Counts phased-in permanents on the battlefield whose layer-2 controller is
//! `seat` and whose card types meet each `flag::PER_TYPE` casting record's
//! `per_types` mask, summing `pips * count` (saturating) across active records.
//!
//! Cost: zero reads past one flag test when the face has no `per_type()` record;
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

/// The total cost reduction from every active `per_type()` casting record on
/// `(card, face)` for `seat` (CR 702.41a, 702.41b).
#[inline]
pub(super) fn reduction<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    card: u16,
    face: u8,
) -> Result<Pips, StepError> {
    let prog = cx.env.derive.prog;
    if !prog.has_casting() || !chars::casting_active(prog, card, face).any(|c| c.per_type()) {
        return Ok([0; 8]);
    }
    count_reduction(cx, seat, card, face)
}

#[inline(never)]
fn count_reduction<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    card: u16,
    face: u8,
) -> Result<Pips, StepError> {
    let prog = cx.env.derive.prog;
    let mut records = [Casting::NONE; MAX_PER_FACE];
    let mut n = 0usize;
    for &c in chars::casting_active(prog, card, face).filter(|c| c.per_type()) {
        if let Some(slot) = records.get_mut(n) {
            *slot = c;
            n += 1;
        }
    }
    cx.pull(ViewId::Chars)?;
    let v = cx.d.view();
    let r = cx.g.regions();
    let bf = zone::battlefield(r.n);
    let mut counts = [0u8; MAX_PER_FACE];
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
        if e.controller() != seat {
            continue;
        }
        let types = chars::types(&e);
        for (rec, count) in records.iter().zip(counts.iter_mut()).take(n) {
            if types & rec.per_types != 0 {
                *count = count.saturating_add(1);
            }
        }
    }
    let mut red: Pips = [0; 8];
    for (rec, &count) in records.iter().zip(counts.iter()).take(n) {
        if count == 0 {
            continue;
        }
        for (dst, &p) in red.iter_mut().zip(rec.pips.iter()) {
            *dst = dst.saturating_add(p.saturating_mul(count));
        }
    }
    Ok(red)
}
