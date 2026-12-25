//! `gx-core::control::step::untap`: the untap turn-based action (CR 502.3)
//! and next-untap locks (CR 502.3, 611.2a, 701.43, 701.43a).
//!
//! Permanents the active seat controls untap simultaneously (one event batch).
//! A locked permanent holds a `LinkSet` record with link [`EXERT_LINK`] whose
//! `value` stores the bitmask of the seats whose next untap step skips it (bits
//! `0..8`: exerted, CR 701.43a, or "your next untap step", CR 109.5) and
//! [`SKIP_UNTAP_BIT`] (bit 8) for a controller-following "doesn't untap during
//! its controller's next untap step" lock (CR 502.3, 611.2a). During active
//! seat `a`'s untap step, any permanent with bit `a` set, or with
//! [`SKIP_UNTAP_BIT`] set while its current layer-2 controller is `a`, is
//! skipped and the matching bit(s) are cleared from the record (`LinkClear`
//! when no other bit remains or the owner left, else `LinkSet` with the
//! remaining bits), so the permanent untaps on its controller's following untap
//! step.
//!
//! A permanent whose signature says it does not untap (CR 502.3, the rules
//! layer's spare bit; `chars::cant_untap`) is skipped too. Its exert or
//! next-untap mark, if any, still clears at that step: the next untap step has
//! happened, so the one-shot effect is used up even when another effect also
//! kept it tapped.
//!
//! Cost: one free-mask check (`none_used(r.links_free, r.links.len())`) per
//! untap step when no link records are live; the cold helpers run only when
//! at least one link record exists.

use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::{self, ObjRef};
use gx_state::zone::{self, status};
use gx_view::chars;
use gx_view::derive::{Buffer, View, ViewId};

use super::super::combat::require::{EXERT_LINK, SKIP_UNTAP_BIT};
use super::{Ctx, GameStore, StepError, ends, entry, propose, stage};

/// Up to 1,280 slots (the eight-seat store's S), one bit per slot.
struct SlotBits([u64; 20]);

impl SlotBits {
    const EMPTY: Self = Self([0; 20]);

    fn set(&mut self, slot: u16) {
        let i = usize::from(slot);
        if let Some(w) = self.0.get_mut(i / 64) {
            *w |= 1u64 << (i % 64);
        }
    }

    fn has(&self, slot: u16) -> bool {
        let i = usize::from(slot);
        self.0
            .get(i / 64)
            .is_some_and(|w| w & (1u64 << (i % 64)) != 0)
    }
}

/// Permanents locked for the active seat's untap step.
struct Exerted {
    /// Slots that must stay tapped during this untap step.
    skip: SlotBits,
    /// Slots whose [`SKIP_UNTAP_BIT`] matched the active seat as its current
    /// layer-2 controller and must be cleared when this untap step finishes.
    ctl_clear: SlotBits,
    any: bool,
}

impl Exerted {
    const EMPTY: Self = Self {
        skip: SlotBits::EMPTY,
        ctl_clear: SlotBits::EMPTY,
        any: false,
    };
}

/// Current controller of live slot `si`, reading layer 2 from `view` when
/// present (CR 613.1b, D12).
fn controller_of(slots: &[Slot], view: &View<'_>, si: u16) -> Option<usize> {
    let i = usize::from(si);
    let base = slots.get(i)?.controller();
    let ctl = chars::get(view, i).map_or(base, |e| e.controller());
    Some(usize::from(ctl))
}

/// Collects every live permanent locked for `seat`'s next untap step: exerted
/// by `seat` (CR 701.43a) or carrying [`SKIP_UNTAP_BIT`] while currently
/// controlled by `seat` (CR 502.3, 611.2a). `any` is also true when a stale or
/// untapped matching [`EXERT_LINK`] row exists, so [`clear`] still reclaims it.
#[inline(never)]
fn collect<G: GameStore>(g: &mut G, view: &View<'_>, seat: usize) -> Exerted {
    let mut out = Exerted::EMPTY;
    let Some(bit) = 1u16.checked_shl(seat as u32) else {
        return out;
    };
    let r = g.regions();
    for i in crate::marks::used_rows(r.links_free, r.links.len()) {
        let Some(rec) = r.links.get(i) else {
            break;
        };
        if rec.link != EXERT_LINK {
            continue;
        }
        // Engine point (CR 701.43a): wrong, an exerted permanent untaps anyway.
        let bit_hit = rec.value & bit != 0 && !gx_state::mutant::on("exert-untaps-anyway");
        let has_ctl = rec.value & SKIP_UNTAP_BIT != 0;
        if !bit_hit && !has_ctl {
            continue;
        }
        let resolved = store::resolve(r.slots, ObjRef::from_u32(rec.owner));
        let ctl_hit =
            has_ctl && resolved.is_none_or(|si| controller_of(r.slots, view, si) == Some(seat));
        if !bit_hit && !ctl_hit {
            continue;
        }
        out.any = true;
        if let Some(si) = resolved {
            out.skip.set(si);
            if ctl_hit {
                out.ctl_clear.set(si);
            }
        }
    }
    out
}

/// Collects up to `ops.len()` [`EXERT_LINK`] rows matching `bit` or
/// `ctl_clear` as `(row, owner, remaining_mask)`; `remaining_mask == 0` clears
/// the row.
fn next_clears<G: GameStore>(
    g: &mut G,
    bit: u16,
    ctl_clear: &SlotBits,
    ops: &mut [(usize, u32, u16)],
) -> usize {
    let mut k = 0;
    let r = g.regions();
    for i in crate::marks::used_rows(r.links_free, r.links.len()) {
        if k == ops.len() {
            break;
        }
        let Some(rec) = r.links.get(i) else {
            break;
        };
        if rec.link != EXERT_LINK {
            continue;
        }
        let bit_hit = rec.value & bit != 0;
        let resolved = store::resolve(r.slots, ObjRef::from_u32(rec.owner));
        let ctl_hit =
            rec.value & SKIP_UNTAP_BIT != 0 && resolved.is_none_or(|si| ctl_clear.has(si));
        if !bit_hit && !ctl_hit {
            continue;
        }
        let drop = (if bit_hit { bit } else { 0 }) | (if ctl_hit { SKIP_UNTAP_BIT } else { 0 });
        let rest = rec.value & !drop;
        let keep = rest != 0 && resolved.is_some();
        if let Some(slot) = ops.get_mut(k) {
            *slot = (i, rec.owner, if keep { rest } else { 0 });
            k += 1;
        }
    }
    k
}

/// Consumes `seat`'s bit and any matched [`SKIP_UNTAP_BIT`] from every live
/// [`EXERT_LINK`] row at `seat`'s untap step (CR 502.3, 611.2a, 701.43a),
/// emitting `LinkClear` when no other bit remains (or the owner left) and
/// `LinkSet` otherwise.
#[inline(never)]
fn clear<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: usize,
    ctl_clear: &SlotBits,
) -> Result<(), StepError> {
    let Some(bit) = 1u16.checked_shl(seat as u32) else {
        return Ok(());
    };
    // Engine point `exert-never-clears` (CR 701.43a): the exert mark outlasts
    // the next untap step.
    if gx_state::mutant::on("exert-never-clears") {
        return Ok(());
    }
    let mut ops = [(0usize, 0u32, 0u16); 16];
    loop {
        let k = next_clears(cx.g, bit, ctl_clear, &mut ops);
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

/// Whether the creature in `slot`, controlled by another seat `ctl`, untaps in the active
/// seat's untap step: `ctl` has a rule that untaps its creatures in each other player's untap
/// step (CR 502.3, 611.3a).
fn also_untaps<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ctl: u8,
    slot: u16,
) -> Result<bool, StepError> {
    if !cx.env.derive.prog.has_player_rules() {
        return Ok(false);
    }
    let creature = chars::get(&cx.d.view(), usize::from(slot))
        .is_some_and(|e| chars::types(&e) & gx_view::sba_cand::ty::CREATURE != 0);
    Ok(creature
        && !gx_state::mutant::on("untap-others-steps-ignored")
        && crate::control::player_rules::any(cx, ctl, gx_prog::player_rule::kind::UNTAP_OTHERS)?)
}

/// The untap step's turn-based actions (CR 502.1, 502.2, 502.3, 703.4a to
/// 703.4c): phasing, then day and night, then the active seat's permanents
/// untap (`here`: the active seat is still in the game).
pub(super) fn step<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: u16,
    a: usize,
    here: bool,
) -> Result<(), StepError> {
    // Engine point (CR 703.4a): wrong, the permanents untap before phasing.
    let early = here && gx_state::mutant::on("untap-before-phase-in");
    if early {
        untap(cx, f, a)?;
    }
    // CR 702.26f, 502.3: a "for as long as" effect whose source phased out has ended before the
    // permanents untap, so what it had taken untaps with its own controller's. Engine point:
    // wrong, it lasts until the next check, in the upkeep.
    if crate::control::phasing::untap(cx)? && !gx_state::mutant::on("phasing-ends-effects-late") {
        super::end_durations(cx, f, gx_view::ce::Point::Check)?;
    }
    // CR 703.4b, 732.2: day and night, after phasing and before untapping.
    crate::control::daynight::untap(cx, f)?;
    if here && !early {
        untap(cx, f, a)?;
    }
    Ok(())
}

/// CR 502.3: the permanents the active seat controls untap, simultaneously
/// (one event batch); control is the layer-2 controller from `chars` (D12,
/// CR 613.1b). Phased-out permanents are treated as though
/// they do not exist (702.26b); permanents exerted for `a` or carrying a
/// controller-following next-untap lock while controlled by `a` stay tapped
/// for this untap step and clear their matched lock (CR 502.3, 611.2a,
/// 701.43a).
pub(super) fn untap<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: u16,
    a: usize,
) -> Result<(), StepError> {
    // Engine point (CR 703.1, 703.4c): wrong, the untap step untaps nothing.
    if gx_state::mutant::on("untap-step-lost") {
        return Ok(());
    }
    // Engine point (CR 703.4c): wrong, the seat after the active one untaps.
    let a = if gx_state::mutant::on("untap-next-seat") {
        (a + 1) % cx.seats()
    } else {
        a
    };
    let bf = zone::battlefield(cx.layout_seats());
    cx.pull(ViewId::Chars)?;
    let has_links = {
        let r = cx.g.regions();
        !ends::none_used(r.links_free, r.links.len())
    };
    let exerted = if has_links {
        let view = cx.d.view();
        collect(cx.g, &view, a)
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
            // CR 502.3, 611.3a: a creature its controller's rule untaps in this step too.
            if st & status::TAPPED != 0 && also_untaps(cx, ctl, o.slot)? {
                let ev = untap_event(cx.g, o);
                stage(cx, n, ev)?;
                n += 1;
            }
            continue;
        }
        if chars::cant_untap(&cx.d.view(), usize::from(o.slot)) {
            continue;
        }
        if exerted.any && exerted.skip.has(o.slot) {
            continue;
        }
        let ev = untap_event(cx.g, o);
        stage(cx, n, ev)?;
        n += 1;
    }
    propose(cx, f, n)?;
    if exerted.any {
        clear(cx, a, &exerted.ctl_clear)?;
    }
    Ok(())
}
