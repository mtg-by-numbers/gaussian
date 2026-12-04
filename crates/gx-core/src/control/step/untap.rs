//! `gx-core::control::step::untap`: the untap turn-based action (CR 502.3)
//! and exerted permanents (CR 701.43, 701.43a).
//!
//! Permanents the active seat controls untap simultaneously (one event batch).
//! An exerted permanent holds a `LinkSet` record with link [`EXERT_LINK`]
//! whose `value` is the bitmask of seats whose next untap step skips untapping
//! it. During active seat `a`'s untap step, any permanent with bit `a` set is
//! skipped and bit `a` is cleared from every such record (`LinkClear` when no
//! other seat remains or the owner left, else `LinkSet` with the remaining
//! seats), so the permanent untaps on its controller's following untap step.
//!
//! A permanent whose signature says it does not untap (CR 502.3, the rules
//! layer's spare bit; `chars::cant_untap`) is skipped too. Its exert mark, if
//! any, still clears at that step: the next untap step has happened, so
//! CR 701.43a's effect is used up even when another effect also kept it tapped.
//!
//! Cost: one free-mask check (`none_used(r.links_free, r.links.len())`) per
//! untap step when no link records are live; the cold helpers run only when
//! at least one link record exists.

use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::{self, ObjRef};
use gx_state::zone::{self, status};
use gx_view::chars;
use gx_view::derive::{Buffer, ViewId};

use super::super::combat::require::EXERT_LINK;
use super::{Ctx, GameStore, StepError, ends, entry, propose, stage};

/// Up to 1,280 slots (the eight-seat store's S), one bit per slot.
struct Exerted {
    bits: [u64; 20],
    any: bool,
}

impl Exerted {
    const EMPTY: Self = Self {
        bits: [0; 20],
        any: false,
    };

    fn set(&mut self, slot: u16) {
        let i = usize::from(slot);
        if let Some(w) = self.bits.get_mut(i / 64) {
            *w |= 1u64 << (i % 64);
        }
    }

    fn has(&self, slot: u16) -> bool {
        let i = usize::from(slot);
        self.bits
            .get(i / 64)
            .is_some_and(|w| w & (1u64 << (i % 64)) != 0)
    }
}

/// Collects every live permanent exerted for `seat`'s next untap step
/// (CR 701.43a). `any` is also true when a stale or untapped [`EXERT_LINK`]
/// row names `seat`, so [`clear`] still reclaims it.
#[inline(never)]
fn collect<G: GameStore>(g: &mut G, seat: usize) -> Exerted {
    let mut out = Exerted::EMPTY;
    let Some(bit) = 1u16.checked_shl(seat as u32) else {
        return out;
    };
    let r = g.regions();
    let len = r.links.len();
    for (w_idx, &word) in r.links_free.iter().enumerate() {
        let base = w_idx * 32;
        if base >= len {
            break;
        }
        let mut live = !word;
        while live != 0 {
            let b = live.trailing_zeros() as usize;
            live &= live - 1;
            let i = base + b;
            let Some(rec) = r.links.get(i) else {
                break;
            };
            if rec.link != EXERT_LINK || rec.value & bit == 0 {
                continue;
            }
            out.any = true;
            if let Some(si) = store::resolve(r.slots, ObjRef::from_u32(rec.owner)) {
                out.set(si);
            }
        }
    }
    out
}

/// Collects up to `ops.len()` [`EXERT_LINK`] rows holding `bit` as
/// `(row, owner, remaining_mask)`; `remaining_mask == 0` clears the row.
fn next_clears<G: GameStore>(g: &mut G, bit: u16, ops: &mut [(usize, u32, u16)]) -> usize {
    let mut k = 0;
    let r = g.regions();
    let len = r.links.len();
    for (w_idx, &word) in r.links_free.iter().enumerate() {
        let base = w_idx * 32;
        if base >= len || k == ops.len() {
            break;
        }
        let mut live = !word;
        while live != 0 && k < ops.len() {
            let b = live.trailing_zeros() as usize;
            live &= live - 1;
            let i = base + b;
            let Some(rec) = r.links.get(i) else {
                break;
            };
            if rec.link != EXERT_LINK || rec.value & bit == 0 {
                continue;
            }
            let rest = rec.value & !bit;
            let keep = rest != 0 && store::resolve(r.slots, ObjRef::from_u32(rec.owner)).is_some();
            if let Some(slot) = ops.get_mut(k) {
                *slot = (i, rec.owner, if keep { rest } else { 0 });
                k += 1;
            }
        }
    }
    k
}

/// Consumes `seat`'s bit from every live [`EXERT_LINK`] row at `seat`'s untap
/// step (CR 701.43a), emitting `LinkClear` when no other seat remains (or the
/// owner left) and `LinkSet` otherwise.
#[inline(never)]
fn clear<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: usize,
) -> Result<(), StepError> {
    let Some(bit) = 1u16.checked_shl(seat as u32) else {
        return Ok(());
    };
    let mut ops = [(0usize, 0u32, 0u16); 16];
    loop {
        let k = next_clears(cx.g, bit, &mut ops);
        if k == 0 {
            return Ok(());
        }
        let b = cx.batch()?;
        for &(row, owner, rest) in ops.iter().take(k) {
            let ev = if rest == 0 {
                Event::new(K::LinkClear, b).with_c(row as u32)
            } else {
                Event::new(K::LinkSet, b)
                    .with_a(owner)
                    .with_b(u32::from(EXERT_LINK) | (u32::from(rest) << 16))
            };
            cx.emit_with(&ev, &[])?;
        }
    }
}

/// CR 122.1d: a permanent with a stun counter that would become untapped
/// has one stun counter removed instead; otherwise it untaps (CR 701.26a).
fn untap_event<G: GameStore>(g: &mut G, o: ObjRef) -> Event {
    let r = g.regions();
    r.slots.get(usize::from(o.slot)).map_or_else(
        || Event::untap(0, o.to_u32()),
        |s| crate::stun::untap_or_unstun(o.slot, r.counter_spill, s),
    )
}

/// CR 502.3: the permanents the active seat controls untap, simultaneously
/// (one event batch); control is the layer-2 controller from `chars` (D12,
/// CR 613.1b; REVIEW-main F7). Phased-out permanents are treated as though
/// they do not exist (702.26b); permanents exerted for `a` stay tapped for
/// this untap step and clear their exert mark (CR 701.43a).
pub(super) fn untap<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: u16,
    a: usize,
) -> Result<(), StepError> {
    let bf = zone::battlefield(cx.layout_seats());
    cx.pull(ViewId::Chars)?;
    let has_links = {
        let r = cx.g.regions();
        !ends::none_used(r.links_free, r.links.len())
    };
    let exerted = if has_links {
        collect(cx.g, a)
    } else {
        Exerted::EMPTY
    };
    let mut n = 0;
    let mut i = 0;
    while let Some((o, st, base, _)) = entry(cx.g, bf, i) {
        i += 1;
        if st & status::TAPPED == 0 || st & status::PHASED_OUT != 0 {
            continue;
        }
        let ctl = chars::get(&cx.d.view(), usize::from(o.slot)).map_or(base, |e| e.controller());
        if ctl as usize != a {
            continue;
        }
        if chars::cant_untap(&cx.d.view(), usize::from(o.slot)) {
            continue;
        }
        if exerted.any && exerted.has(o.slot) {
            continue;
        }
        let ev = untap_event(cx.g, o);
        stage(cx, n, ev)?;
        n += 1;
    }
    propose(cx, f, n)?;
    if exerted.any {
        clear(cx, a)?;
    }
    Ok(())
}
